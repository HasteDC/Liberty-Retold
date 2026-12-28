use liberty_graphics::LightSource;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(i32)]
pub enum EffectType {
    #[default]
    None = 0,
    ExplosionSmall = 1,
    ExplosionMedium = 2,
    ExplosionLarge = 3,
    ExplosionDebris = 4,
    ExplosionShip = 5,
    ExplosionMissile = 6,
    ExplosionMine = 7,
    MuzzleFlash = 8,
    MuzzleLargeFlash = 9,
    MissileDrive = 10,
    WeaponProjectile = 11,
    WeaponLargeProjectile = 12,
    WeaponImpact = 13,
    WeaponLargeImpact = 14,
    WeaponCounterMeasure = 15,
    WeaponMine = 16,
    DamageHull = 17,
    DamageLargeShield = 18,
    DamageShield = 19,
    DamageCruise = 20,
    DamageSmoke = 21,
    DamageLargeSmoke = 22,
    DebrisTrail = 23,
    EngineContrail = 24,
    EngineTrail = 25,
    EngineLargeTrail = 26,
    EngineFire = 27,
    EngineLargeFire = 28,
    EngineThruster = 29,
    EquipCloak = 30,
    EquipLargeCloak = 31,
    EquipAttached = 32,
    EquipAttachedLarge = 33,
    EquipAttachedInsanelyLarge = 34,
    MiscDust = 35,
    MotionDust = 36,
    JumpEffects = 37,
    JumpGateEffects = 38,
    LaneActive = 39,
    LaneTube = 40,
    LaneShip = 41,
    LaneShipTravel = 42,
    CustomEffects = 43,
    CodeProjectileEffect = 44,
    TractorBeam = 45,
    Flashlight = 46,
    Unknown = 47,
}

impl EffectType {
    /** What the light of such an effect comes from. */
    pub fn light_source(self) -> LightSource {
        match self {
            Self::MuzzleFlash
            | Self::MuzzleLargeFlash
            | Self::MissileDrive
            | Self::WeaponProjectile
            | Self::WeaponLargeProjectile
            | Self::WeaponCounterMeasure
            | Self::WeaponMine
            | Self::CodeProjectileEffect => LightSource::Shot,
            Self::WeaponImpact
            | Self::WeaponLargeImpact
            | Self::DamageHull
            | Self::DamageLargeShield
            | Self::DamageShield
            | Self::DamageCruise => LightSource::Hit,
            Self::ExplosionSmall
            | Self::ExplosionMedium
            | Self::ExplosionLarge
            | Self::ExplosionDebris
            | Self::ExplosionShip
            | Self::ExplosionMissile
            | Self::ExplosionMine
            | Self::DamageSmoke
            | Self::DamageLargeSmoke
            | Self::DebrisTrail => LightSource::Explosion,
            Self::EngineContrail
            | Self::EngineTrail
            | Self::EngineLargeTrail
            | Self::EngineFire
            | Self::EngineLargeFire
            | Self::EngineThruster => LightSource::Engine,
            Self::Flashlight => LightSource::Lamp,
            _ => LightSource::Effect,
        }
    }

    pub const ALL: [EffectType; 48] = [
        EffectType::None,
        EffectType::ExplosionSmall,
        EffectType::ExplosionMedium,
        EffectType::ExplosionLarge,
        EffectType::ExplosionDebris,
        EffectType::ExplosionShip,
        EffectType::ExplosionMissile,
        EffectType::ExplosionMine,
        EffectType::MuzzleFlash,
        EffectType::MuzzleLargeFlash,
        EffectType::MissileDrive,
        EffectType::WeaponProjectile,
        EffectType::WeaponLargeProjectile,
        EffectType::WeaponImpact,
        EffectType::WeaponLargeImpact,
        EffectType::WeaponCounterMeasure,
        EffectType::WeaponMine,
        EffectType::DamageHull,
        EffectType::DamageLargeShield,
        EffectType::DamageShield,
        EffectType::DamageCruise,
        EffectType::DamageSmoke,
        EffectType::DamageLargeSmoke,
        EffectType::DebrisTrail,
        EffectType::EngineContrail,
        EffectType::EngineTrail,
        EffectType::EngineLargeTrail,
        EffectType::EngineFire,
        EffectType::EngineLargeFire,
        EffectType::EngineThruster,
        EffectType::EquipCloak,
        EffectType::EquipLargeCloak,
        EffectType::EquipAttached,
        EffectType::EquipAttachedLarge,
        EffectType::EquipAttachedInsanelyLarge,
        EffectType::MiscDust,
        EffectType::MotionDust,
        EffectType::JumpEffects,
        EffectType::JumpGateEffects,
        EffectType::LaneActive,
        EffectType::LaneTube,
        EffectType::LaneShip,
        EffectType::LaneShipTravel,
        EffectType::CustomEffects,
        EffectType::CodeProjectileEffect,
        EffectType::TractorBeam,
        EffectType::Flashlight,
        EffectType::Unknown,
    ];
}
