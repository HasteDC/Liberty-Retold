use crate::ClientConfig;
use crate::ClientMain;
use crate::PerformanceOptions;
use crate::bases::BaseSupport;
use crate::common::DisplayManager;
use crate::common::DisplayMode;
use crate::common::ResourceStrings;
use crate::screens::GraphicsPreset;
use crate::screens::NeuroNetPreferences;
use crate::screens::PreferenceOption;
use liberty_game::common::StringId;
use liberty_graphics::{AntiAliasing, Lighting};
use liberty_platform::WindowMode;
use liberty_rendering::interop::RenderHost;
use std::rc::Rc;

/** What a drop-down shows: all there is to choose from, and what is chosen. */
pub struct OptionChoices {
    pub names: Vec<String>,
    pub chosen: Option<usize>,
    /** What stands in its box. */
    pub label: String,
}

impl OptionChoices {
    fn new(names: Vec<String>, chosen: Option<usize>) -> Self {
        let label = chosen.and_then(|chosen| names.get(chosen).cloned());
        Self {
            label: label.unwrap_or_default(),
            names,
            chosen,
        }
    }
}

/** An option with a list of values, and what they are called. */
struct ListedOption {
    ids: StringId,
    values: &'static [f32],
    names: &'static [StringId],
}

impl ListedOption {
    const ALL: [Self; 6] = [
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_SHADOWS,
            values: &[0.0, 1.0, 2.0, 3.0],
            names: &[
                NeuroNetPreferences::IDS_OFF,
                NeuroNetPreferences::IDS_LOW,
                NeuroNetPreferences::IDS_MEDIUM,
                NeuroNetPreferences::IDS_HIGH,
            ],
        },
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_SHADOW_DISTANCE,
            values: &[1.0, 2.0, 4.0],
            names: &[StringId(2519), StringId(2520), StringId(2521)],
        },
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_EFFECTS,
            values: &[0.0, 1.0, 2.0, 3.0],
            names: &[
                NeuroNetPreferences::IDS_LOW,
                NeuroNetPreferences::IDS_MEDIUM,
                NeuroNetPreferences::IDS_HIGH,
                NeuroNetPreferences::IDS_ULTRA,
            ],
        },
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_NEBULA,
            values: &[0.5, 1.0],
            names: &[StringId(2513), StringId(2514)],
        },
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_FRAME_RATE_LIMIT,
            values: &[0.0, 30.0, 60.0, 120.0, 144.0],
            names: &[
                NeuroNetPreferences::IDS_OFF,
                StringId(2522),
                StringId(2523),
                StringId(2524),
                StringId(2525),
            ],
        },
        Self {
            ids: NeuroNetPreferences::IDS_OPTION_PERFORMANCE_METRICS,
            values: &[0.0, 1.0, 2.0],
            names: &NeuroNetPreferences::IDS_PERFORMANCE_METRICS,
        },
    ];

    fn find(ids: StringId) -> Option<Self> {
        Self::ALL.into_iter().find(|option| option.ids == ids)
    }

    fn choices(&self) -> OptionChoices {
        let value = PerformanceOptions::value(self.ids);
        let away = |index: &usize| (self.values[*index] - value).abs();
        let nearest = (0..self.values.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        OptionChoices::new(self.names.iter().copied().map(name).collect(), nearest)
    }
}

fn name(ids: StringId) -> String {
    ResourceStrings::load(ids, 64)
}

fn chosen_display() -> Rc<DisplayMode> {
    ClientConfig::current().display.clone()
}

/** The page with the graphics options. */
impl NeuroNetPreferences {
    pub fn is_classic() -> bool {
        chosen_display().lighting.get() == Lighting::Original
    }

    /** All rows of the page, of which the classic style shows fewer. */
    pub fn graphics_options(dust: Option<Rc<PreferenceOption>>) -> Vec<Rc<PreferenceOption>> {
        let title = |ids: StringId| {
            let option = PreferenceOption::new();
            option.ids.set(ids);
            option.name_only.set(true);
            option
        };
        let row = |ids: StringId, tip: StringId, default: i32, is_list: bool| {
            let option = PreferenceOption::new();
            option.ids.set(ids);
            option.tool_tip_ids.set(tip);
            option.default_percent.set(default);
            option.is_slider.set(is_list);
            option
        };
        let list = |ids, tip, default| row(ids, tip, default, true);
        let switch = |ids, tip, default| row(ids, tip, default, false);
        let modern = |option: Rc<PreferenceOption>| {
            option.modern_only.set(true);
            option
        };
        /** The preset sets it. */
        const BY_PRESET: i32 = -1;
        let mut options = vec![
            title(Self::IDS_PICTURE),
            list(Self::IDS_OPTION_LIGHTING, Self::IDS_OPTION_LIGHTING_TIP, 0),
            modern(list(
                Self::IDS_OPTION_QUALITY,
                Self::IDS_OPTION_QUALITY_TIP,
                GraphicsPreset::recommended() as i32,
            )),
            list(
                Self::IDS_OPTION_ANTI_ALIASING,
                Self::IDS_OPTION_ANTI_ALIASING_TIP,
                BY_PRESET,
            ),
            modern(title(Self::IDS_LIGHT_AND_SHADOW)),
            modern(list(
                Self::IDS_OPTION_SHADOWS,
                Self::IDS_OPTION_SHADOWS_TIP,
                BY_PRESET,
            )),
            modern(list(
                Self::IDS_OPTION_SHADOW_DISTANCE,
                Self::IDS_OPTION_SHADOW_DISTANCE_TIP,
                BY_PRESET,
            )),
            modern(switch(
                Self::IDS_OPTION_ASTEROID_SHADOWS,
                Self::IDS_OPTION_ASTEROID_SHADOWS_TIP,
                BY_PRESET,
            )),
            modern(switch(
                Self::IDS_OPTION_AMBIENT_OCCLUSION,
                Self::IDS_OPTION_AMBIENT_OCCLUSION_TIP,
                BY_PRESET,
            )),
            modern(switch(
                Self::IDS_OPTION_VOLUMETRIC_LIGHTING,
                Self::IDS_OPTION_VOLUMETRIC_LIGHTING_TIP,
                BY_PRESET,
            )),
            modern(switch(
                Self::IDS_OPTION_SUN_RAYS,
                Self::IDS_OPTION_SUN_RAYS_TIP,
                100,
            )),
            modern(switch(
                Self::IDS_OPTION_BLOOM,
                Self::IDS_OPTION_BLOOM_TIP,
                100,
            )),
            title(Self::IDS_SPACE),
            modern(list(
                Self::IDS_OPTION_EFFECTS,
                Self::IDS_OPTION_EFFECTS_TIP,
                BY_PRESET,
            )),
            list(
                Self::IDS_OPTION_NEBULA,
                Self::IDS_OPTION_NEBULA_TIP,
                BY_PRESET,
            ),
        ];
        options.extend(dust);
        options.extend([
            title(Self::IDS_SYSTEM),
            switch(Self::IDS_OPTION_V_SYNC, Self::IDS_OPTION_V_SYNC_TIP, 100),
            list(
                Self::IDS_OPTION_FRAME_RATE_LIMIT,
                Self::IDS_OPTION_FRAME_RATE_LIMIT_TIP,
                0,
            ),
            list(
                Self::IDS_OPTION_PERFORMANCE_METRICS,
                Self::IDS_OPTION_PERFORMANCE_METRICS_TIP,
                0,
            ),
        ]);
        options
    }

    /** What there is to choose from, for an option with a drop-down. */
    pub fn choices_of(&self, ids: StringId) -> Option<OptionChoices> {
        match ids {
            Self::IDS_OPTION_RESOLUTION => {
                let resolutions = self.resolutions.borrow();
                let names = resolutions.iter().map(|resolution| {
                    Self::format_resolution((resolution.width, resolution.height))
                });
                let size = self.chosen_size.get();
                Some(OptionChoices {
                    names: names.collect(),
                    chosen: self.resolution_position(size),
                    label: Self::format_resolution(size),
                })
            }
            Self::IDS_OPTION_WINDOW_MODE => {
                let modes = WindowMode::OFFERED.iter().copied();
                let chosen = self.chosen_window_mode.get().offered();
                let position = modes.clone().position(|mode| mode == chosen);
                let names = modes.map(|mode| name(Self::IDS_WINDOW_MODES[mode as usize]));
                Some(OptionChoices::new(names.collect(), position))
            }
            Self::IDS_OPTION_ANTI_ALIASING => {
                let offered = Self::offered_anti_aliasing();
                let chosen = chosen_display().anti_aliasing.get();
                let chosen = offered.iter().position(|&offered| offered == chosen);
                let names = offered
                    .into_iter()
                    .map(|anti_aliasing| name(Self::IDS_ANTI_ALIASING[anti_aliasing as usize]));
                Some(OptionChoices::new(names.collect(), chosen))
            }
            Self::IDS_OPTION_LIGHTING => {
                let offered = Self::offered_lighting();
                let chosen = chosen_display().lighting.get();
                let chosen = offered.iter().position(|&offered| offered == chosen);
                let names = offered
                    .into_iter()
                    .map(|lighting| name(Self::IDS_LIGHTING[lighting as usize]));
                Some(OptionChoices::new(names.collect(), chosen))
            }
            Self::IDS_OPTION_QUALITY => {
                let names = [
                    Self::IDS_LOW,
                    Self::IDS_MEDIUM,
                    Self::IDS_HIGH,
                    Self::IDS_ULTRA,
                ]
                .map(name);
                let chosen = GraphicsPreset::ALL
                    .into_iter()
                    .position(Self::is_preset_chosen);
                let mut choices = OptionChoices::new(names.to_vec(), chosen);
                if chosen.is_none() {
                    choices.label = name(Self::IDS_CUSTOM);
                }
                Some(choices)
            }
            _ => ListedOption::find(ids).map(|option| option.choices()),
        }
    }

    /** Chooses something from the list of an option. False if it has none. */
    pub fn choose(&self, ids: StringId, position: usize) -> bool {
        match ids {
            Self::IDS_OPTION_RESOLUTION => {
                if let Some(mode) = self.resolutions.borrow().get(position) {
                    self.chosen_size.set((mode.width, mode.height));
                }
            }
            Self::IDS_OPTION_WINDOW_MODE => {
                if let Some(&mode) = WindowMode::OFFERED.get(position) {
                    self.chosen_window_mode.set(mode);
                }
            }
            Self::IDS_OPTION_ANTI_ALIASING => {
                if let Some(&anti_aliasing) = Self::offered_anti_aliasing().get(position) {
                    self.change_display(|mode| mode.anti_aliasing.set(anti_aliasing));
                }
            }
            Self::IDS_OPTION_LIGHTING => {
                if let Some(&lighting) = Self::offered_lighting().get(position) {
                    self.change_display(|mode| mode.lighting.set(lighting));
                }
            }
            Self::IDS_OPTION_QUALITY => {
                if let Some(&preset) = GraphicsPreset::ALL.get(position) {
                    self.choose_preset(preset);
                }
            }
            _ => {
                let Some(option) = ListedOption::find(ids) else {
                    return false;
                };
                if let Some(&value) = option.values.get(position) {
                    PerformanceOptions::set_value(ids, value);
                }
            }
        }
        true
    }

    fn choose_preset(&self, preset: GraphicsPreset) {
        for (name, value) in preset.options() {
            PerformanceOptions::require_callback(name).set(value);
        }
        let anti_aliasing = Self::preset_anti_aliasing(preset);
        self.change_display(|mode| mode.anti_aliasing.set(anti_aliasing));
    }

    fn is_preset_chosen(preset: GraphicsPreset) -> bool {
        chosen_display().anti_aliasing.get() == Self::preset_anti_aliasing(preset)
            && preset
                .options()
                .into_iter()
                .all(|(name, value)| PerformanceOptions::require_callback(name).applied() == value)
    }

    fn preset_anti_aliasing(preset: GraphicsPreset) -> AntiAliasing {
        let anti_aliasing = preset.anti_aliasing();
        if Self::offered_anti_aliasing().contains(&anti_aliasing) {
            anti_aliasing
        } else {
            AntiAliasing::Off
        }
    }

    /** At once, and without asking whether to keep it: the size of the picture stays. */
    fn change_display(&self, change: impl FnOnce(&DisplayMode)) {
        if self.apply_options_when_read.get() {
            return;
        }
        let display = chosen_display();
        let mode = display.duplicate();
        change(&mode);
        if mode.anti_aliasing.get() == display.anti_aliasing.get()
            && mode.lighting.get() == display.lighting.get()
        {
            return;
        }
        if !self.in_game.get() {
            BaseSupport::refresh_view();
        }
        DisplayManager::set_display_mode(ClientMain::main_window(), &mode);
    }

    fn offered_anti_aliasing() -> Vec<AntiAliasing> {
        let pipeline = RenderHost::pipeline();
        let pipeline = pipeline.borrow();
        AntiAliasing::ALL
            .into_iter()
            .filter(|&anti_aliasing| pipeline.supports_anti_aliasing(anti_aliasing))
            .collect()
    }

    fn offered_lighting() -> Vec<Lighting> {
        let pipeline = RenderHost::pipeline();
        let pipeline = pipeline.borrow();
        Lighting::ALL
            .into_iter()
            .filter(|&lighting| pipeline.supports_lighting(lighting))
            .collect()
    }
}
