//! Owner: lane IMPL-BEHAVIOR-KERNEL-PASS2 (decision 2026-11-26-33). The one `BehaviorSequenceEnableByMission` verdict
//! (docs/verification/NATIVE_BEHAVIOR_KERNEL_PASS2.md section 2.4, the hub's rulings 1 and 3 on review of #771), and
//! the bridge's answers to the behavior kernel's pass 2 (`ow_vm::mission_conditions`). AI-assisted (Claude Code).
//!
//! **One verdict** ([`verdict`]), from a [`MissionSystem`]'s current state. **Every rule is UNVERIFIED in the running
//! game.**
//! - not objective-specific: the linked mission's status against `MissionStatesToLinkTo`. The system's own mission has
//!   its status; **every other mission is NotStarted** (no record), as the bridge's `GetMissionStatus` answers;
//! - objective-specific: `LinkedObjective` None is false. Otherwise the objective's state (the system's objective
//!   rules for its own mission, NotStarted for every other) against `ObjectiveStatesToLinkTo`. An objective outside its
//!   mission is false, reported to the caller ([`Verdict::outside`]);
//! - a true verdict with a non-empty `ObjectiveSetRestrictions` stays true only while one listed set of the system's
//!   own mission is active.
//!
//! **The Fire slice's difference** (the hub's ruling 3, narrowed by review of #775, item 1): the C++ verdict
//! (`src/slice.cpp`) counts a mission in the slice's completed set as Complete. **Reference keeps that**: given a
//! `completed` set, under `ParityMode::Reference` a mission other than the system's own that the set names is Complete.
//! **Off** follows the bridge's `GetMissionStatus`, which has only the system's own mission, so every other mission is
//! NotStarted. The slice asks this verdict with its set; the bridge's answers pass none.
//!
//! **The answers** ([`BridgeAnswers`]): the verdict above for the bridge's mission, and "is this mission Complete"
//! (only the bridge's own can be). The bridge installs them in Off ([`install`]); the kernel reads them.

use std::rc::Rc;

use ow_core::{DetSet, ParityMode};
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;
use ow_vm::mission_conditions::MissionConditionAnswers;

use crate::tracker::{MissionError, MissionSystem, Status, field, prop, ref_path};

/// The status field names of `MissionStatesToLinkTo`, by status index.
const STATUS_FIELDS: [&str; 4] = ["bNotStarted", "bActive", "bReadyToTurnIn", "bComplete"];

/// A verdict, with the objective path when the condition names an objective outside its mission (then false).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub value: bool,
    pub outside: Option<String>,
}

/// `condition`'s verdict from `m`'s current state (module documentation). Reads only.
pub fn verdict(
    vm: &Vm,
    m: &MissionSystem,
    condition: ObjRef,
    completed: Option<&DetSet<String>>,
) -> Result<Verdict, MissionError> {
    let linked = ref_path(vm, prop(&vm.space, condition, "LinkedMission")?.as_ref())?;
    let own = linked == m.path();
    let truth = |vm: &Vm, v: Option<&Value>| v.is_some_and(|v| v.truth(&vm.space.names));
    let specific = truth(
        vm,
        prop(&vm.space, condition, "bIsObjectiveSpecific")?.as_ref(),
    );
    let mut value = if !specific {
        let reference_complete = vm.parity == ParityMode::Reference && completed.is_some_and(|c| c.contains(&linked));
        let state = if own {
            STATUS_FIELDS[usize::from(m.status().index())]
        } else if reference_complete {
            "bComplete"
        } else {
            "bNotStarted"
        };
        let states = prop(&vm.space, condition, "MissionStatesToLinkTo")?;
        truth(vm, states.as_ref().and_then(|v| field(&vm.space, v, state)))
    } else {
        let objective = ref_path(vm, prop(&vm.space, condition, "LinkedObjective")?.as_ref())?;
        if objective.is_empty() {
            return Ok(Verdict {
                value: false,
                outside: None,
            });
        }
        let state = if own {
            m.objective_state(&objective)
        } else {
            "NotStarted"
        };
        if state.is_empty() {
            return Ok(Verdict {
                value: false,
                outside: Some(objective),
            });
        }
        let states = prop(&vm.space, condition, "ObjectiveStatesToLinkTo")?;
        let bit = format!("b{state}");
        truth(vm, states.as_ref().and_then(|v| field(&vm.space, v, &bit)))
    };
    if value
        && let Some(Value::Array(list)) = prop(&vm.space, condition, "ObjectiveSetRestrictions")?
        && !list.is_empty()
    {
        value = false;
        if own {
            for set in list.iter() {
                if m.set_active(&ref_path(vm, Some(set))?) {
                    value = true;
                    break;
                }
            }
        }
    }
    Ok(Verdict {
        value,
        outside: None,
    })
}

/// A mission error as the VM's error: a VM error as it is, any other as a script error naming the call.
fn to_vm(e: MissionError) -> VmError {
    match e {
        MissionError::Vm(v) => v,
        other => VmError::Script {
            function: "the mission condition's verdict".to_string(),
            message: other.to_string(),
        },
    }
}

/// The bridge's answers (module documentation).
pub struct BridgeAnswers {
    mission: MissionSystem,
}

impl MissionConditionAnswers for BridgeAnswers {
    fn verdict(&self, vm: &Vm, condition: ObjRef) -> Result<bool, VmError> {
        verdict(vm, &self.mission, condition, None)
            .map(|v| v.value)
            .map_err(to_vm)
    }

    fn mission_complete(&self, vm: &Vm, mission: ObjRef) -> Result<bool, VmError> {
        let own = mission == self.mission.definition()
            || ow_behavior::provider::stock_path(vm, mission).map_err(|e| to_vm(e.into()))?
                == self.mission.path();
        Ok(own && self.mission.status() == Status::Complete)
    }

    /// BL2_MMO fork: only the bridge's own mission has a record.
    fn may_have_started(&self, vm: &Vm, mission: ObjRef) -> Result<bool, VmError> {
        Ok(mission == self.mission.definition()
            || ow_behavior::provider::stock_path(vm, mission).map_err(|e| to_vm(e.into()))? == self.mission.path())
    }
}

/// Installs the bridge's answers for `mission` as the VM's mission-condition service (Off; the bridge calls it).
pub fn install(vm: &mut Vm, mission: &MissionSystem) -> Result<(), VmError> {
    ow_vm::mission_conditions::install(
        vm,
        Rc::new(BridgeAnswers {
            mission: mission.clone(),
        }),
    )
}

/// BL2_MMO fork (AI-assisted, Claude Code): the answers of a world with **no mission started** (a new character, before
/// any mission system is wired), by [`verdict`]'s own rule with no own mission: every mission NotStarted, every
/// objective NotStarted, and an `ObjectiveSetRestrictions` list never met (no own mission has an active set). No
/// mission is Complete. UNVERIFIED in game, as the verdict is. A world with a mission bridge installs its own answers
/// over these ([`install`] replaces them).
pub struct NoMissionsStarted;

impl MissionConditionAnswers for NoMissionsStarted {
    fn verdict(&self, vm: &Vm, condition: ObjRef) -> Result<bool, VmError> {
        let truth = |v: Option<&Value>| v.is_some_and(|v| v.truth(&vm.space.names));
        let specific = truth(prop(&vm.space, condition, "bIsObjectiveSpecific").map_err(to_vm)?.as_ref());
        let value = if !specific {
            let states = prop(&vm.space, condition, "MissionStatesToLinkTo").map_err(to_vm)?;
            truth(states.as_ref().and_then(|v| field(&vm.space, v, "bNotStarted")))
        } else {
            let objective = ref_path(vm, prop(&vm.space, condition, "LinkedObjective").map_err(to_vm)?.as_ref()).map_err(to_vm)?;
            if objective.is_empty() {
                return Ok(false);
            }
            let states = prop(&vm.space, condition, "ObjectiveStatesToLinkTo").map_err(to_vm)?;
            truth(states.as_ref().and_then(|v| field(&vm.space, v, "bNotStarted")))
        };
        if value
            && let Some(Value::Array(list)) = prop(&vm.space, condition, "ObjectiveSetRestrictions").map_err(to_vm)?
            && !list.is_empty()
        {
            return Ok(false);
        }
        Ok(value)
    }

    fn mission_complete(&self, _vm: &Vm, _mission: ObjRef) -> Result<bool, VmError> {
        Ok(false)
    }

    fn may_have_started(&self, _vm: &Vm, _mission: ObjRef) -> Result<bool, VmError> {
        Ok(false)
    }
}

/// Installs [`NoMissionsStarted`] as the VM's mission-condition service unless one is installed.
pub fn install_no_missions(vm: &mut Vm) -> Result<(), VmError> {
    if ow_vm::mission_conditions::answers(vm)?.is_some() {
        return Ok(());
    }
    ow_vm::mission_conditions::install(vm, Rc::new(NoMissionsStarted))
}
