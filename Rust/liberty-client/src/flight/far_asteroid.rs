use std::collections::{BTreeSet, HashMap};

use glam::Vec3;

use crate::flight::FieldVertex;

/** An asteroid with fewer faces, for where the difference is too small to be seen. */
pub struct FarAsteroid {
    pub vertices: Vec<FieldVertex>,
    pub indices: Vec<u16>,
    /** How far its outline is at most beside that of the whole asteroid. */
    pub error: f32,
}

impl FarAsteroid {
    /** At most so many faces are left. */
    const FACES: usize = 12;
    /** The number of directions that outlines are compared in. */
    const WAYS: usize = 64;

    pub fn new(vertices: &[FieldVertex], indices: &[u16]) -> Self {
        let (vertices_at, faces) = Self::joined(vertices, indices);
        let mut corners: Vec<Vec3> = vertices_at
            .iter()
            .map(|here| vertices[usize::from(here[0])].position)
            .collect();
        let ways = Self::ways();
        let whole = Self::outline(&corners, faces.as_flattened(), &ways);
        let surface = Self::surface(&corners, &faces);
        let faces = Self::fewer(&corners, faces, &ways);

        // What is left lies inside of the asteroid and has to grow, to cover as much of the view.
        let middle = corners.iter().sum::<Vec3>() / corners.len().max(1) as f32;
        let scale = (surface / Self::surface(&corners, &faces)).sqrt();
        if scale.is_finite() {
            for corner in &mut corners {
                *corner = middle + (*corner - middle) * scale.min(1.25);
            }
        }
        let error = Self::error(
            &Self::outline(&corners, faces.as_flattened(), &ways),
            &whole,
        );
        let (vertices, indices) = Self::lit(vertices, &vertices_at, &corners, &faces);
        Self {
            vertices,
            indices,
            error,
        }
    }

    /** The vertices that lie in the same place, for each corner, and the faces by their corners. */
    fn joined(vertices: &[FieldVertex], indices: &[u16]) -> (Vec<Vec<u16>>, Vec<[u16; 3]>) {
        let mut vertices_at: Vec<Vec<u16>> = Vec::new();
        let mut places = HashMap::new();
        let corner_of: Vec<u16> = (0..)
            .zip(vertices)
            .map(|(index, vertex)| {
                let place = vertex.position.to_array().map(f32::to_bits);
                let corner = *places.entry(place).or_insert(vertices_at.len());
                if corner == vertices_at.len() {
                    vertices_at.push(Vec::new());
                }
                vertices_at[corner].push(index);
                corner as u16
            })
            .collect();
        let (faces, _) = indices.as_chunks();
        let faces = faces
            .iter()
            .map(|face| face.map(|index| corner_of[usize::from(index)]));
        (vertices_at, faces.collect())
    }

    /** Directions that are spread evenly. */
    fn ways() -> Vec<Vec3> {
        (0..Self::WAYS)
            .map(|index| {
                let height = 1.0 - (2 * index + 1) as f32 / Self::WAYS as f32;
                let (sine, cosine) = (index as f32 * 2.39996).sin_cos();
                let across = (1.0 - height * height).sqrt();
                Vec3::new(across * cosine, height, across * sine)
            })
            .collect()
    }

    /** Takes away corner after corner, each time the one that the outline misses least. Its faces go to the corner beside
    it that leaves the body largest, so that none of them folds inward. */
    fn fewer(corners: &[Vec3], mut faces: Vec<[u16; 3]>, ways: &[Vec3]) -> Vec<[u16; 3]> {
        let whole = Self::outline(corners, faces.as_flattened(), ways);
        while faces.len() > Self::FACES {
            let used: BTreeSet<u16> = faces.as_flattened().iter().copied().collect();
            let missed = |gone: u16| {
                let others: Vec<u16> = used.iter().copied().filter(|&one| one != gone).collect();
                Self::error(&Self::outline(corners, &others, ways), &whole)
            };
            let gone = used
                .iter()
                .map(|&corner| (missed(corner), corner))
                .min_by(|(first, _), (second, _)| first.total_cmp(second))
                .map_or(0, |(_, corner)| corner);
            faces = faces
                .iter()
                .filter(|face| face.contains(&gone))
                .flatten()
                .filter(|&&beside| beside != gone)
                .map(|&beside| Self::moved(&faces, gone, beside))
                .map(|faces| (Self::volume(corners, &faces), faces))
                .max_by(|(first, _), (second, _)| first.total_cmp(second))
                .map(|(_, faces)| faces)
                .unwrap_or_default();
        }
        faces
    }

    /** The faces that are left when one corner is moved onto another. */
    fn moved(faces: &[[u16; 3]], from: u16, to: u16) -> Vec<[u16; 3]> {
        faces
            .iter()
            .map(|face| face.map(|corner| if corner == from { to } else { corner }))
            .filter(|face| face[0] != face[1] && face[1] != face[2] && face[2] != face[0])
            .collect()
    }

    /** The vertices and indices of the faces. They are lit as the asteroid is at their corners, on the side they look to:
    what is thin has two. */
    fn lit(
        vertices: &[FieldVertex],
        vertices_at: &[Vec<u16>],
        corners: &[Vec3],
        faces: &[[u16; 3]],
    ) -> (Vec<FieldVertex>, Vec<u16>) {
        let here = |corner: u16| {
            let here = &vertices_at[usize::from(corner)];
            here.iter().map(|&vertex| &vertices[usize::from(vertex)])
        };
        // The faces of a mesh all go around the same way.
        let outward = faces
            .iter()
            .map(|face| {
                let normals = here(face[0]).map(|vertex| vertex.normal).sum::<Vec3>();
                Self::across(corners, face).dot(normals)
            })
            .sum::<f32>()
            .signum();
        let mut lit: Vec<FieldVertex> = Vec::new();
        let mut indices = Vec::new();
        for face in faces {
            let across = Self::across(corners, face) * outward;
            for &corner in face {
                let normal = here(corner)
                    .map(|vertex| vertex.normal)
                    .filter(|normal| normal.dot(across) > 0.0)
                    .sum::<Vec3>();
                let position = corners[usize::from(corner)];
                let normal = normal.normalize_or(across.normalize_or_zero());
                let index = lit
                    .iter()
                    .position(|vertex| vertex.position == position && vertex.normal == normal)
                    .unwrap_or(lit.len());
                if index == lit.len() {
                    let like = here(corner).next().copied().unwrap_or_default();
                    lit.push(FieldVertex {
                        position,
                        normal,
                        ..like
                    });
                }
                indices.push(index as u16);
            }
        }
        (lit, indices)
    }

    /** How far these corners reach in each direction. */
    fn outline(corners: &[Vec3], used: &[u16], ways: &[Vec3]) -> Vec<f32> {
        ways.iter()
            .map(|way| {
                used.iter()
                    .map(|&index| corners[usize::from(index)].dot(*way))
                    .fold(f32::MIN, f32::max)
            })
            .collect()
    }

    /** How far two outlines are beside each other at most. */
    fn error(outline: &[f32], other: &[f32]) -> f32 {
        outline
            .iter()
            .zip(other)
            .map(|(one, other)| (one - other).abs())
            .fold(0.0, f32::max)
    }

    /** Twice the surface. A quarter of it is what a round body covers, seen from anywhere. */
    fn surface(corners: &[Vec3], faces: &[[u16; 3]]) -> f32 {
        faces
            .iter()
            .map(|face| Self::across(corners, face).length())
            .sum()
    }

    /** Six times the volume between the faces. */
    fn volume(corners: &[Vec3], faces: &[[u16; 3]]) -> f32 {
        faces
            .iter()
            .map(|face| {
                let [first, second, third] = face.map(|corner| corners[usize::from(corner)]);
                first.dot(second.cross(third))
            })
            .sum::<f32>()
            .abs()
    }

    /** The direction a face looks in or the opposite one, as long as twice its surface. */
    fn across(corners: &[Vec3], face: &[u16; 3]) -> Vec3 {
        let [first, second, third] = face.map(|corner| corners[usize::from(corner)]);
        (second - first).cross(third - first)
    }
}

#[cfg(test)]
mod tests {
    use super::FarAsteroid;
    use crate::flight::FieldVertex;
    use glam::Vec3;

    /** A ball of 160 faces, none of which share their corners. */
    fn ball() -> (Vec<FieldVertex>, Vec<u16>) {
        const ROUND: usize = 10;
        const HIGH: usize = 9;
        let place = |around: usize, up: usize| {
            let (sine, cosine) =
                ((around % ROUND) as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
            let (across, height) = (up as f32 / HIGH as f32 * std::f32::consts::PI).sin_cos();
            Vec3::new(across * cosine, height, across * sine) * 30.0
        };
        let mut vertices = Vec::new();
        for up in 0..HIGH {
            for around in 0..ROUND {
                let [low, beside] = [place(around, up), place(around + 1, up)];
                let [above, opposite] = [place(around, up + 1), place(around + 1, up + 1)];
                for face in [[low, beside, above], [beside, opposite, above]] {
                    if (face[1] - face[0]).cross(face[2] - face[0]).length() > 0.001 {
                        vertices.extend(face.map(|position| FieldVertex {
                            position,
                            normal: position.normalize(),
                            ..FieldVertex::default()
                        }));
                    }
                }
            }
        }
        let indices = (0..vertices.len() as u16).collect();
        (vertices, indices)
    }

    #[test]
    fn few_faces_cover_as_much_as_all() {
        let (vertices, indices) = ball();
        assert_eq!(indices.len(), 160 * 3);
        let far = FarAsteroid::new(&vertices, &indices);
        assert!(far.indices.len() <= FarAsteroid::FACES * 3 && far.indices.len() >= 8 * 3);
        assert!(far.error > 0.0 && far.error < 30.0 * 0.35, "{}", far.error);
        let surface = |vertices: &[FieldVertex], indices: &[u16]| {
            let positions: Vec<Vec3> = vertices.iter().map(|vertex| vertex.position).collect();
            FarAsteroid::surface(&positions, indices.as_chunks().0)
        };
        let share = surface(&far.vertices, &far.indices) / surface(&vertices, &indices);
        assert!(share > 0.9 && share < 1.01, "{share}");
        for corner in &far.vertices {
            assert!(corner.normal.dot(corner.position) > 0.0);
        }
    }

    #[test]
    fn a_simple_asteroid_stays_as_it_is() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z].map(|position| FieldVertex {
            position,
            ..FieldVertex::default()
        });
        let indices = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
        let far = FarAsteroid::new(&corners, &indices);
        for (now, before) in far.indices.iter().zip(indices) {
            let corner = far.vertices[usize::from(*now)];
            assert_eq!(corner.position, corners[usize::from(before)].position);
        }
        assert!(far.error < 0.0001);
    }
}
