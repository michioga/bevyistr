/// One FrontISTR !HEAT interval. Zero increment denotes steady state.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct HeatControl {
    pub increment: f64,
    pub duration: Option<f64>,
    pub minimum_increment: Option<f64>,
    pub max_temperature_change: Option<f64>,
    pub iterations: Option<u32>,
    pub tolerance: Option<f64>,
    pub beta: Option<f64>,
}
impl HeatControl {
    pub fn valid(&self) -> bool {
        self.increment.is_finite()
            && self.increment >= 0.
            && (if self.increment == 0. {
                self.duration.is_none()
            } else {
                self.duration
                    .is_some_and(|v| v.is_finite() && v >= self.increment)
            })
            && self
                .minimum_increment
                .is_none_or(|v| v.is_finite() && v >= 0. && v <= self.increment)
            && self
                .max_temperature_change
                .is_none_or(|v| v.is_finite() && v >= 0.)
            && self
                .iterations
                .is_none_or(|n| (1..=i32::MAX as u32).contains(&n))
            && self.tolerance.is_none_or(|v| v.is_finite() && v > 0.)
            && self.beta.is_none_or(|v| (0.0..=1.0).contains(&v))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatFluxKind {
    Node,
    Body,
    Face(u8),
}
#[derive(Debug, Clone, PartialEq)]
pub struct HeatFlux {
    pub kind: HeatFluxKind,
    /// Original global ID or group. Heat projects use a single mesh.
    pub target: String,
    pub value: f64,
    pub amplitude: Option<String>,
}

impl HeatFlux {
    pub fn valid(&self) -> bool {
        (group_name(&self.target) || self.target.parse::<i32>().is_ok_and(|n| n > 0))
            && self.value.is_finite()
            && !matches!(self.kind, HeatFluxKind::Face(7..))
            && self.amplitude.as_deref().is_none_or(group_name)
    }
}

fn group_name(s: &str) -> bool {
    s.len() <= 63
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

#[derive(Debug, Clone, PartialEq)]
pub struct InitialTemperature {
    pub node_group: String,
    pub temperature: f64,
}
impl InitialTemperature {
    pub fn valid(&self) -> bool {
        group_name(&self.node_group) && self.temperature.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatExchangeKind {
    Film,
    Radiation,
}

impl HeatExchangeKind {
    pub fn prefix(self) -> char {
        match self {
            Self::Film => 'F',
            Self::Radiation => 'R',
        }
    }
}

/// None selects an SGROUP, Some(n) an element or EGROUP face.
/// Preserve F0/R0 even though FrontISTR maps them to the first face.
#[derive(Debug, Clone, PartialEq)]
pub struct HeatExchange {
    pub kind: HeatExchangeKind,
    pub target: String,
    pub face: Option<u8>,
    pub coefficient: f64,
    pub ambient: f64,
    pub coefficient_amp: Option<String>,
    pub ambient_amp: Option<String>,
}
impl HeatExchange {
    pub fn keyword(&self) -> &'static str {
        match (self.kind, self.face.is_some()) {
            (HeatExchangeKind::Film, true) => "FILM",
            (HeatExchangeKind::Film, false) => "SFILM",
            (HeatExchangeKind::Radiation, true) => "RADIATE",
            (HeatExchangeKind::Radiation, false) => "SRADIATE",
        }
    }

    pub fn valid(&self) -> bool {
        (group_name(&self.target)
            || (self.face.is_some() && self.target.parse::<i32>().is_ok_and(|id| id > 0)))
            && self.face.is_none_or(|n| n <= 6)
            && self.coefficient.is_finite()
            && self.coefficient >= 0.
            && self.ambient.is_finite()
            && self.coefficient_amp.as_deref().is_none_or(group_name)
            && self.ambient_amp.as_deref().is_none_or(group_name)
    }
}
