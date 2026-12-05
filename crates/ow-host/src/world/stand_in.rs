//! BL2_MMO fork (AI-assisted, Claude Code). The front end's character stand-in (`WillowGame.PlayerStandIn`), the 3D
//! figure the menus show behind the lists.
//!
//! `PlayerStandIn.Initialize` builds the figure with the script native `InstanceDataHelper.InitializeBodyComposition`
//! (mode 4, or 5 in the foreground), and the stand-in's mesh (`PlayerMeshComp`) is set by the engine during that build,
//! not by script. `ow-world` ports the native for the pawn only and refuses every script caller
//! (`body_composition::SCRIPT_CALL`). Loading a character from the Load Character screen runs `Initialize`, so that
//! refusal stopped the load half way, with the "Loading selected character" box left up (seen headless, 2026-12-05).
//!
//! This host draws no 3D scene behind its menus, so a stand-in it built would never be seen. Its answer for a
//! stand-in owner: no body is built and nothing is written, so `PlayerMeshComp` stays None and `Initialize` skips the
//! mesh steps, as its own `None` test allows. Counted, so a run says it happened. Every other script caller keeps
//! `ow-world`'s refusal. **A port answer, UNVERIFIED**: the real build (modes 4 and 5, the stand-in's mesh hook) has
//! no analyst note yet; it is needed once the menus' 3D scene is drawn.

use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ow_world::world::body_composition::FUNCTION;

/// The stand-in's class.
pub const STAND_IN: &str = "WillowGame.PlayerStandIn";

/// Counts of what this module answered, in the play report.
#[derive(Default)]
pub struct StandIns {
    pub counts: std::collections::BTreeMap<String, usize>,
}

impl StandIns {
    /// The report lines.
    pub fn lines(&self) -> Vec<String> {
        self.counts.iter().map(|(k, n)| format!("stand-ins {k} x{n}")).collect()
    }
}

fn initialize_body_composition(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let owner = match c.arg(0)? {
        Value::Object(Some(o)) => Some(*o),
        _ => None,
    };
    let stand_in = c.vm.find_class(STAND_IN).ok();
    let is_stand_in = match (owner, stand_in) {
        (Some(o), Some(base)) => {
            let class = c.vm.space.heap.get(o)?.class;
            c.vm.space.classes.is_child_of(class, base)
        }
        _ => false,
    };
    if !is_stand_in {
        // Every other caller goes to `ow-world`'s script native (the own-field owners; the rest stay NotYet there).
        return ow_world::world::body_composition::native(c);
    }
    if let Some(s) = c.vm.service::<StandIns>() {
        *s.borrow_mut().counts.entry("a menu stand-in's body not built (no 3D menu scene is drawn)".to_string()).or_insert(0) += 1;
    }
    Ok(Value::None)
}

/// Replaces `ow-world`'s binding of the script native (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<StandIns>().is_none() {
        vm.add_service(StandIns::default())?;
    }
    if let Ok(id) = vm.find_function(FUNCTION) {
        vm.replace_native_for(id, std::rc::Rc::new(initialize_body_composition))?;
    }
    Ok(())
}
