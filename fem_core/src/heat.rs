/// One FrontISTR !HEAT interval. Zero increment denotes steady state.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct HeatInterval {
    pub increment: f64,
    pub duration: Option<f64>,
    pub minimum_increment: Option<f64>,
    pub max_temperature_change: Option<f64>,
    pub iterations: Option<u32>,
    pub tolerance: Option<f64>,
}
impl HeatInterval {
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
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeBasis {
    Step,
    Total,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TimeSchedule {
    Explicit(Vec<f64>),
    Generate { start: f64, end: f64, interval: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimePoints {
    pub name: String,
    pub basis: Option<TimeBasis>,
    pub schedule: TimeSchedule,
}

impl TimePoints {
    pub fn valid(&self) -> bool {
        group_name(&self.name)
            && match &self.schedule {
                TimeSchedule::Explicit(times) => {
                    !times.is_empty()
                        && times.iter().all(|t| t.is_finite() && *t >= 0.)
                        && times.windows(2).all(|t| t[0] < t[1])
                }
                TimeSchedule::Generate {
                    start,
                    end,
                    interval,
                } => {
                    *start >= 0.
                        && end >= start
                        && interval.is_finite()
                        && *interval > 0.
                        && (end - start) / interval < i32::MAX as f64 - 1.
                }
            }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeatControl {
    pub rows: Vec<HeatInterval>,
    pub beta: Option<f64>,
    pub timepoints: Option<String>,
}

impl Default for HeatControl {
    fn default() -> Self {
        Self {
            rows: vec![HeatInterval::default()],
            beta: None,
            timepoints: None,
        }
    }
}

impl HeatControl {
    pub fn valid(&self) -> bool {
        !self.rows.is_empty()
            && self.rows.iter().all(HeatInterval::valid)
            && self.beta.is_none_or(|v| (0.0..=1.0).contains(&v))
            && self.timepoints.as_deref().is_none_or(group_name)
    }
    pub fn has_steady(&self) -> bool {
        self.rows.iter().any(|r| r.increment == 0.)
    }
    pub fn mode(&self) -> &'static str {
        match (
            self.has_steady(),
            self.rows.iter().any(|r| r.increment > 0.),
        ) {
            (true, true) => "MIXED",
            (false, true) => "TRANSIENT",
            _ => "STEADY",
        }
    }
    pub fn validate_tables(&self, tables: &[TimePoints]) -> Result<(), &'static str> {
        let mut names = std::collections::HashSet::new();
        for table in tables {
            if !table.valid() || !names.insert(table.name.to_ascii_uppercase()) {
                return Err("TIME_POINTS requires valid times and unique table names");
            }
        }
        if self
            .timepoints
            .as_ref()
            .is_some_and(|name| !names.contains(&name.to_ascii_uppercase()))
        {
            return Err("HEAT TIMEPOINTS references an undefined TIME_POINTS table");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatFluxKind {
    Node,
    Body,
    Face(u8),
    /// Named MSH surface group (!SFLUX).
    Surface,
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
        (group_name(&self.target)
            || (self.kind != HeatFluxKind::Surface && self.target.parse::<i32>().is_ok_and(|n| n > 0)))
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
    pub fn valid_applied(&self) -> bool {
        self.valid() || (self.node_group.parse::<i32>().is_ok_and(|id| id > 0)
            && self.temperature.is_finite())
    }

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

impl crate::FixedTemperature {
    pub fn valid(&self) -> bool {
        (group_name(&self.node_group) || self.node_group.parse::<i32>().is_ok_and(|id| id > 0))
            && self.temperature.is_finite()
            && self.amplitude.as_deref().is_none_or(group_name)
    }
}
