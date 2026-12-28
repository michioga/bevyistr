//! Reversible edits of AnalysisSetup. The baseline mirrors the live setup,
//! while each entry owns only the side absent from the current state.
use fem_core::*;

#[derive(Debug, Clone)]
struct Splice<T> {
    start: usize,
    live_len: usize,
    saved: Vec<T>,
}

impl<T: Clone + PartialEq> Splice<T> {
    fn capture(old: &mut Vec<T>, new: &[T]) -> Option<Self> {
        let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if start == old.len() && start == new.len() {
            return None;
        }
        let suffix = old[start..]
            .iter()
            .rev()
            .zip(new[start..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let replacement = &new[start..new.len() - suffix];
        let saved = old
            .splice(start..old.len() - suffix, replacement.iter().cloned())
            .collect();
        Some(Self {
            start,
            live_len: replacement.len(),
            saved,
        })
    }

    fn flip(&mut self, live: &mut Vec<T>, baseline: &mut Vec<T>) {
        let range = self.start..self.start + self.live_len;
        baseline.splice(range.clone(), self.saved.iter().cloned());
        self.live_len = self.saved.len();
        self.saved = live
            .splice(range, std::mem::take(&mut self.saved))
            .collect();
    }
}

// One declaration for capture and replay. The exhaustive destructure makes a
// newly added setup field a compile error until its history policy is chosen.
macro_rules! setup_changes {
    (lists { $($list:ident : $items:ty => $splice:ident),* $(,)? }
     values { $($field:ident : $ty:ty => $value:ident),* $(,)? }) => {
        #[derive(Debug, Clone)]
        enum Change {
            $($splice(Splice<$items>),)*
            $($value(Box<$ty>),)*
            PrescribedValue(usize, f32),
        }

        impl SetupDelta {
            pub(super) fn capture(old: &mut AnalysisSetup, new: &AnalysisSetup) -> Self {
                let mut changes = Vec::new();
                // A prescribed displacement edit leaves the potentially large
                // target list intact. Do this before comparing the remaining fields.
                if old.boundary_conditions.len() == new.boundary_conditions.len() {
                    for (i, (a, b)) in old.boundary_conditions.iter_mut()
                        .zip(&new.boundary_conditions).enumerate() {
                        if a.value != b.value {
                            changes.push(Change::PrescribedValue(i, std::mem::replace(&mut a.value, b.value)));
                        }
                    }
                }
                let AnalysisSetup { $($list,)* $($field,)* } = new;
                $(if let Some(edit) = Splice::capture(&mut old.$list, $list) {
                    changes.push(Change::$splice(edit));
                })*
                $(if old.$field != *$field {
                    changes.push(Change::$value(Box::new(std::mem::replace(&mut old.$field, $field.clone()))));
                })*
                Self(changes)
            }

            pub(super) fn flip(&mut self, live: &mut AnalysisSetup, baseline: &mut AnalysisSetup) {
                // Undo in reverse order. The flipped operations then redo in forward order.
                self.0.reverse();
                for change in &mut self.0 {
                    match change {
                        $(Change::$splice(edit) => edit.flip(&mut live.$list, &mut baseline.$list),)*
                        $(Change::$value(saved) => {
                            std::mem::swap(&mut live.$field, saved.as_mut());
                            baseline.$field.clone_from(&live.$field);
                        },)*
                        Change::PrescribedValue(i, saved) => {
                            std::mem::swap(&mut live.boundary_conditions[*i].value, saved);
                            baseline.boundary_conditions[*i].value = live.boundary_conditions[*i].value;
                        }
                    }
                }
            }
        }
    };
}

setup_changes! {
    lists {
        amplitudes: Amplitude => Amplitudes,
        boundary_conditions: BoundaryCondition => Boundaries,
        nodal_loads: NodalLoad => NodalLoads,
        distributed_loads: DistributedLoad => DistributedLoads,
        materials: FemMaterial => Materials,
        sections: Section => Sections,
        mpc_equations: MpcEquation => Equations,
        import_issues: SetupImportIssue => Issues,
    }
    values {
        solver: SolverSettings => Solver,
        output: OutputSettings => Output,
        frontistr_control: FrontistrControlSettings => Control,
        frontistr_partition: Option<FrontistrPartitionSettings> => Partition,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SetupDelta(Vec<Change>);

impl SetupDelta {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[cfg(test)]
    pub(super) fn constraint_bytes(&self) -> usize {
        self.0
            .iter()
            .map(|change| match change {
                Change::Boundaries(edit) => edit
                    .saved
                    .iter()
                    .map(|bc| bc.nodes.capacity() * size_of::<NodeId>())
                    .sum(),
                _ => 0,
            })
            .sum()
    }
}
