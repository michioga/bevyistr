//! Inline editing of constant elastic, hyperelastic and fluid material properties.
//!
//! Text is a draft until Enter; changing the material, model, or page abandons
//! that draft. Values are in the model's unit system, never implicitly converted.

use crate::layout::ChildSceneExt;
use crate::layout::{SidebarPage, UiInputCapture};
use crate::materials_ui::SelectedMaterialForSection;
use crate::measurement::editable_value;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::{EditableText, EditableTextFilter, TextCursorStyle};
use bevy::ui_widgets::SelectAllOnFocus;
use fem_core::{
    AnalysisSetup, FemMaterial, FemModelVersion, Hyperelastic, Plasticity, UiKeyboardState,
};

const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.58, 0.66, 0.70);
const INPUT_BORDER: Color = Color::srgba(0.34, 0.40, 0.44, 0.72);
const INPUT_FOCUS: Color = Color::srgb(0.57, 0.86, 0.92);
const INPUT_ERROR: Color = Color::srgb(0.98, 0.36, 0.30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaterialField {
    Young,
    Poisson,
    Density,
    Viscosity,
    C10,
    C01,
    Mu,
    LambdaM,
    D,
}

impl MaterialField {
    const ALL: [Self; 9] = [
        Self::Young,
        Self::Poisson,
        Self::Viscosity,
        Self::C10,
        Self::C01,
        Self::Mu,
        Self::LambdaM,
        Self::D,
        Self::Density,
    ];

    fn coefficient(self, law: &mut Hyperelastic) -> Option<&mut f64> {
        match (self, law) {
            (
                Self::C10,
                Hyperelastic::MooneyRivlin { c10, .. } | Hyperelastic::NeoHooke { c10, .. },
            ) => Some(c10),
            (Self::C01, Hyperelastic::MooneyRivlin { c01, .. }) => Some(c01),
            (Self::Mu, Hyperelastic::ArrudaBoyce { mu, .. }) => Some(mu),
            (Self::LambdaM, Hyperelastic::ArrudaBoyce { lambda_m, .. }) => Some(lambda_m),
            (
                Self::D,
                Hyperelastic::NeoHooke { d, .. }
                | Hyperelastic::MooneyRivlin { d, .. }
                | Hyperelastic::ArrudaBoyce { d, .. },
            ) => Some(d),
            _ => None,
        }
    }

    fn available(self, fluid: bool, law: Option<Hyperelastic>) -> bool {
        match self {
            Self::Young | Self::Poisson => !fluid && law.is_none(),
            Self::Viscosity => fluid,
            Self::Density => true,
            _ => law.is_some_and(|mut law| self.coefficient(&mut law).is_some()),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Young => "Young's modulus E",
            Self::Poisson => "Poisson ratio nu",
            Self::Density => "Density rho",
            Self::Viscosity => "Viscosity mu",
            Self::C10 => "C10",
            Self::C01 => "C01",
            Self::Mu => "Modulus mu",
            Self::LambdaM => "Limit lambda_m",
            Self::D => "Compressibility D",
        }
    }

    fn value(self, material: &FemMaterial) -> Option<f64> {
        match self {
            Self::Young => material.young_modulus.map(f64::from),
            Self::Poisson => material.poisson_ratio.map(f64::from),
            Self::Density => material.density.map(f64::from),
            Self::Viscosity => material.dynamic_viscosity.map(f64::from),
            _ => material
                .hyperelastic
                .and_then(|mut law| self.coefficient(&mut law).copied()),
        }
    }

    fn formatted(self, material: &FemMaterial) -> String {
        let value = self.value(material);
        if self.is_coefficient() {
            value.map(|v| v.to_string()).unwrap_or_default()
        } else {
            value_text(value.map(|v| v as f32))
        }
    }

    fn is_coefficient(self) -> bool {
        matches!(
            self,
            Self::C10 | Self::C01 | Self::Mu | Self::LambdaM | Self::D
        )
    }

    fn set(self, material: &mut FemMaterial, value: Option<f64>) {
        let single = value.map(|v| v as f32);
        match self {
            Self::Young => material.young_modulus = single,
            Self::Poisson => material.poisson_ratio = single,
            Self::Density => material.density = single,
            Self::Viscosity => material.dynamic_viscosity = single,
            _ => {
                if let Some(law) = &mut material.hyperelastic
                    && let Some(slot) = self.coefficient(law)
                    && let Some(value) = value
                {
                    *slot = value;
                }
            }
        }
    }
}

#[derive(Component)]
pub(crate) struct MaterialValueInput(MaterialField);
#[derive(Component)]
pub(crate) struct MaterialFields;
#[derive(Component)]
pub(crate) enum MaterialRow {
    Field(MaterialField),
    Units { fluid: bool },
    HyperelasticUnits,
    Plasticity,
}
#[derive(Component)]
pub(crate) struct MaterialEditorStatus;
#[derive(Component)]
pub(crate) struct MaterialEditorHeading;

/// Bitwise values let an imported NaN be displayed and repaired without
/// repeatedly cancelling focus (NaN != NaN under ordinary float equality).
#[derive(Debug, Clone, PartialEq, Eq)]
struct MaterialFingerprint {
    name: String,
    fluid: bool,
    values: [Option<u64>; MaterialField::ALL.len()],
}

impl From<&FemMaterial> for MaterialFingerprint {
    fn from(material: &FemMaterial) -> Self {
        Self {
            name: material.name.clone(),
            fluid: material.is_fluid(),
            values: MaterialField::ALL.map(|field| field.value(material).map(f64::to_bits)),
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct MaterialEditorState {
    context: Option<(u64, Option<MaterialFingerprint>)>,
    error: Option<(MaterialField, &'static str)>,
}

pub(crate) fn spawn_material_exact_editor(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5.0),
            }
            Name::new("MaterialExactEditor")
        })
        .with_children(|editor| {
            editor.spawn_scene(bsn! {
                Text::new("Select or add a material")
                TextFont { font_size: FontSize::Px(10.0), }
                TextColor(TEXT_MAIN)
            })
            .insert(MaterialEditorHeading);
            editor
                .spawn_scene(bsn! {
                    Node {
                        display: Display::None,
                        flex_direction: FlexDirection::Column,
                        row_gap: px(5.0),
                    }
                })
                .insert(MaterialFields)
                .with_children(|fields| {
                    for field in MaterialField::ALL {
                        material_value_row(fields, field);
                    }
                    for (fluid, label) in [
                        (false, "Isotropic elastic | model units\nE: force/length^2; nu: dimensionless; rho: mass/length^3"),
                        (true, "Incompressible Newtonian | model units\nmu: mass/(length*time); rho: mass/length^3"),
                    ] {
                        fields.spawn_scene(bsn! {
                            Text::new(label)
                            TextFont { font_size: FontSize::Px(9.0), }
                            TextColor(TEXT_MUTED)
                        })
                        .insert(MaterialRow::Units { fluid });
                    }
                    fields.spawn_scene(bsn! {
                        Node { display: Display::None, }
                        Text::new("")
                        TextFont { font_size: FontSize::Px(9.5), }
                        TextColor(TEXT_MAIN)
                    })
                    .insert(MaterialRow::Plasticity);
                    fields.spawn_scene(bsn! {
                        Node { display: Display::None }
                        Text::new("")
                        TextFont { font_size: FontSize::Px(9.0) }
                        TextColor(TEXT_MUTED)
                    })
                    .insert(MaterialRow::HyperelasticUnits);
                    crate::plasticity_editor::spawn(fields);
                });
            editor.spawn_scene(bsn! {
                Text::new("")
                TextFont { font_size: FontSize::Px(9.5), }
                TextColor(TEXT_MUTED)
            })
            .insert(MaterialEditorStatus);
        });
}

fn material_value_row(parent: &mut ChildSpawnerCommands, field: MaterialField) {
    parent
        .spawn_scene(bsn! {
            Node {
                width: percent(100.0),
                height: px(27.0),
                align_items: AlignItems::Center,
                column_gap: px(5.0),
            }
        })
        .insert(MaterialRow::Field(field))
        .with_children(|row| {
            row.spawn_scene(bsn! {
                Text::new(field.label())
                Node {
                    width: px(110.0),
                    flex_shrink: 0.0,
                }
                TextFont { font_size: FontSize::Px(9.5) }
                TextColor(TEXT_MAIN)
            });
            row.spawn_scene(bsn! {
                Node {
                    flex_grow: 1.0,
                    min_width: px(65.0),
                    height: percent(100.0),
                    padding: UiRect::axes(px(5.0), px(2.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(px(3.0)),
                }
                TextFont { font_size: FontSize::Px(10.5) }
                TextColor(TEXT_MAIN)
                BackgroundColor(Color::srgba(0.075, 0.09, 0.10, 0.98))
                BorderColor::all(INPUT_BORDER)
                Name::new(format!("MaterialInput_{field:?}"))
            })
            .insert((
                bevy::ui_widgets::TextInput,
                bevy::input_focus::tab_navigation::TabIndex(0),
                EditableText {
                    visible_width: Some(14.0),
                    max_characters: Some(48),
                    allow_newlines: false,
                    ..EditableText::new("")
                },
                EditableTextFilter::new(|c| {
                    c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')
                }),
                TextLayout {
                    justify: Justify::End,
                    ..TextLayout::no_wrap()
                },
                TextCursorStyle {
                    color: INPUT_FOCUS,
                    ..default()
                },
                SelectAllOnFocus,
                UiInputCapture,
                MaterialValueInput(field),
            ));
        });
}

fn parse_material_value(field: MaterialField, text: &str) -> Result<Option<f64>, &'static str> {
    if text.trim().is_empty() && field == MaterialField::Density {
        return Ok(None);
    }
    let parsed = text
        .trim()
        .parse::<f64>()
        .map_err(|_| "enter a finite number")?;
    let value = parsed as f32;
    if !parsed.is_finite() || (!field.is_coefficient() && !value.is_finite()) {
        return Err("enter a finite number");
    }
    let nonzero_mantissa = text
        .trim()
        .split(['e', 'E'])
        .next()
        .unwrap_or_default()
        .bytes()
        .any(|digit| matches!(digit, b'1'..=b'9'));
    if nonzero_mantissa && (parsed == 0.0 || (!field.is_coefficient() && value == 0.0)) {
        return Err("value is too small for the supported precision");
    }
    match field {
        MaterialField::Young | MaterialField::Density | MaterialField::Viscosity if value <= 0.0 => {
            Err("must be greater than zero")
        }
        MaterialField::Poisson if value <= -1.0 || value >= 0.5 => {
            Err("must be greater than -1 and less than 0.5")
        }
        _ if field.is_coefficient() => Ok(Some(parsed)),
        _ => Ok(Some(f64::from(value))),
    }
}

fn value_text(value: Option<f32>) -> String {
    // Shortest round-tripping representation of the stored f32. Formatting to
    // a fixed six decimals would silently alter very small density/nu values.
    value.map(|value| value.to_string()).unwrap_or_default()
}

pub(crate) fn material_numeric_input_system(
    page: Res<SidebarPage>,
    version: Res<FemModelVersion>,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    mut keyboard: ResMut<UiKeyboardState>,
    mut selected: ResMut<SelectedMaterialForSection>,
    mut setup: ResMut<AnalysisSetup>,
    mut state: ResMut<MaterialEditorState>,
    mut inputs: Query<(
        Entity,
        &MaterialValueInput,
        &mut EditableText,
        &mut BorderColor,
    )>,
    mut field_panels: Query<&mut Node, With<MaterialFields>>,
    mut rows: Query<
        (&MaterialRow, &mut Node, Option<&mut Text>),
        (
            Without<MaterialFields>,
            Without<MaterialEditorHeading>,
            Without<MaterialEditorStatus>,
        ),
    >,
    mut headings: Query<&mut Text, With<MaterialEditorHeading>>,
    mut statuses: Query<
        (&mut Text, &mut TextColor),
        (With<MaterialEditorStatus>, Without<MaterialEditorHeading>),
    >,
) {
    if !selected
        .0
        .as_ref()
        .is_some_and(|name| setup.material_by_name(name).is_some())
    {
        if selected.0.is_some() {
            selected.0 = None;
        }
    }
    let index = unique_material_index(&setup, selected.0.as_deref())
        .filter(|&i| setup.materials[i].thermal.is_none());
    let fingerprint = index.map(|index| MaterialFingerprint::from(&setup.materials[index]));
    let context = (version.value, fingerprint);
    let context_changed = state.context.as_ref() != Some(&context);
    let active = *page == SidebarPage::Materials && index.is_some();
    let fluid = index.is_some_and(|i| setup.materials[i].is_fluid());
    let law = index.and_then(|i| setup.materials[i].hyperelastic);
    if context_changed || !active {
        if focus.get().is_some_and(|entity| inputs.contains(entity)) {
            focus.clear();
            keyboard.text_editing = true;
        }
        state.error = None;
        state.context = Some(context);
    }

    let focused = focus.get();
    state.error = None;
    for (entity, field, mut input, mut border) in &mut inputs {
        let is_focused = active && focused == Some(entity) && field.0.available(fluid, law);
        if is_focused && !context_changed {
            if keys.just_pressed(KeyCode::Escape) {
                focus.clear();
                keyboard.text_editing = true;
                state.error = None;
            } else {
                let value =
                    parse_material_value(field.0, &editable_value(&input)).and_then(|value| {
                        if let Some(mut model) = law
                            && let Some(slot) = field.0.coefficient(&mut model)
                            && let Some(value) = value
                        {
                            *slot = value;
                            model.validate()?;
                        }
                        if fluid && value.is_none() {
                            Err("fluid density is required")
                        } else {
                            Ok(value)
                        }
                    });
                match value {
                    Ok(value) => {
                        state.error = None;
                        if keys.just_pressed(KeyCode::Enter) && !input.is_composing() {
                            let index = index.unwrap();
                            if field.0.value(&setup.materials[index]) != value {
                                field.0.set(&mut setup.materials[index], value);
                            }
                            state.context = Some((
                                version.value,
                                Some(MaterialFingerprint::from(&setup.materials[index])),
                            ));
                            focus.clear();
                            keyboard.text_editing = true;
                        }
                    }
                    Err(error) => state.error = Some((field.0, error)),
                }
            }
        }
        if focus.get() != Some(entity) || !active {
            let desired = index
                .map(|i| field.0.formatted(&setup.materials[i]))
                .unwrap_or_default();
            if editable_value(&input) != desired {
                input.editor_mut().set_text(&desired);
                input.queue_edit(bevy::text::TextEdit::TextEnd(false));
            }
        }
        let error = state
            .error
            .is_some_and(|(error_field, _)| field.0 == error_field);
        *border = BorderColor::all(if error {
            INPUT_ERROR
        } else if focus.get() == Some(entity) {
            INPUT_FOCUS
        } else {
            INPUT_BORDER
        });
    }
    for mut panel in &mut field_panels {
        let display = if index.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if panel.display != display {
            panel.display = display;
        }
    }
    let plasticity = index.and_then(|index| setup.materials[index].plasticity.as_ref());
    let time_law = index.and_then(|i| setup.materials[i].time_dependent.as_ref());
    for (row, mut node, text) in &mut rows {
        let visible = match *row {
            MaterialRow::Field(field) => field.available(fluid, law),
            MaterialRow::Units { fluid: fluid_units } => law.is_none() && fluid == fluid_units,
            MaterialRow::HyperelasticUnits => {
                if let (Some(model), Some(mut text)) = (law, text)
                    && (context_changed || text.0.is_empty())
                {
                    let units = match model {
                        Hyperelastic::NeoHooke { .. } => "Neo-Hookean C10 in stress units",
                        Hyperelastic::MooneyRivlin { .. } => "C10, C01 in stress units",
                        Hyperelastic::ArrudaBoyce { .. } => {
                            "mu in stress units, lambda_m dimensionless"
                        }
                    };
                    text.set_if_neq(Text::new(format!(
                        "{units}\nD in inverse stress units, rho in mass/volume"
                    )));
                }
                law.is_some()
            }
            MaterialRow::Plasticity => {
                if let Some(mut text) = text
                    && (setup.is_changed() || context_changed || text.0.is_empty())
                {
                    let summary = match time_law {
                        Some(fem_core::TimeDependentLaw::Viscoelastic(terms)) => {
                            let mut label = format!("Viscoelastic | {} term(s)", terms.len());
                            if let [term] = terms.as_slice() {
                                label.push_str(&format!(
                                    "\nmu = {}, lambda = {}",
                                    term.fraction, term.relaxation_time
                                ));
                            }
                            label
                        }
                        Some(fem_core::TimeDependentLaw::Norton { a, n, m }) => {
                            format!("Norton creep\nA = {a:e}, n = {n}, m = {m}")
                        }
                        None => plasticity.map(plasticity_text).unwrap_or_default(),
                    };
                    text.set_if_neq(Text::new(summary));
                }
                plasticity.is_some() || time_law.is_some()
            }
        };
        let display = if visible { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let heading = index
        .map(|index| {
            let name = &setup.materials[index].name;
            let uses = setup
                .sections
                .iter()
                .filter(|section| section.material_name == *name)
                .count();
            let model = law
                .map(|law| format!(" | {}", law.keyword()))
                .unwrap_or_default();
            format!("{name}{model} | used by {uses} section(s)")
        })
        .unwrap_or_else(|| "Select or add a material".to_string());
    for mut text in &mut headings {
        text.set_if_neq(Text::new(&heading));
    }
    let status = if let Some((field, error)) = state.error {
        format!("{}: {error}; Esc restores", field.label())
    } else if index.is_none() && selected.0.is_some() {
        "Duplicate material names; resolve before editing".to_string()
    } else if index.is_none() {
        "Choose a project material to edit, or select a library material and confirm the assignment".to_string()
    } else if fluid {
        "Enter applies; Esc restores. Viscosity and density must be positive.".to_string()
    } else {
        "Enter applies; Esc restores. Blank rho = unspecified. Editing affects all sections using this material.".to_string()
    };
    for (mut text, mut color) in &mut statuses {
        text.set_if_neq(Text::new(&status));
        color.set_if_neq(TextColor(if state.error.is_some() {
            INPUT_ERROR
        } else {
            TEXT_MUTED
        }));
    }
}

pub(crate) fn unique_material_index(setup: &AnalysisSetup, name: Option<&str>) -> Option<usize> {
    let name = name?;
    let mut matches = setup
        .materials
        .iter()
        .enumerate()
        .filter(|(_, material)| material.name == name);
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn plasticity_text(plasticity: &Plasticity) -> String {
    match plasticity {
        Plasticity::Bilinear {
            initial_yield_stress,
            hardening_modulus,
        } => format!(
            "von Mises | Bilinear\nYield stress: {initial_yield_stress:e}\nHardening modulus: {hardening_modulus:e}"
        ),
        Plasticity::DruckerPrager {
            cohesion,
            friction_deg,
            hardening_modulus,
            dilation_deg,
        } => {
            let h = hardening_modulus.map_or_else(|| "default (0)".to_owned(), |h| h.to_string());
            let psi = dilation_deg.map_or_else(|| "same as phi".to_owned(), |v| format!("{v} deg"));
            format!(
                "Drucker-Prager | Bilinear\nc = {cohesion}, phi = {friction_deg} deg\nH = {h}, psi = {psi}"
            )
        }
        Plasticity::Multilinear(points) => {
            format!("von Mises | Multilinear | {} points", points.len())
        }
    }
}

#[cfg(test)]
#[path = "material_editor_tests.rs"]
pub(crate) mod tests;
