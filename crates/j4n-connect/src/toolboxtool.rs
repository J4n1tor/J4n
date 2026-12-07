//! J4n's toolbox ([`j4n_core::toolbox`]) for the own model doer, in-process: the same table the MCP server lists to a program. The front
//! answers each call for the run's task; `ask_operator` is the loop's own question ([`crate::model::doer`]), so the task waits on the card;
//! the terminal tools are a program's, through its task socket, and are not offered here.

use crate::model::doer::{Gated, ToolOut, Tools};
use crate::model::{Call, Tool};
use j4n_core::gate::ReadOnly;
use j4n_core::place::{Launch, Site};
use j4n_core::toolbox::{Slot, TOOLS, Via, schema};

pub struct ToolboxTools(pub Slot);

impl Tools for ToolboxTools {
    fn specs(&self) -> Vec<Tool> {
        TOOLS.iter().filter(|d| d.via != Via::Term).map(|d| Tool { name: d.name.into(), doc: d.doc.into(), schema: schema(d) }).collect()
    }

    fn gate(&self, _: &Call, _: &str, _: &Site, _: ReadOnly) -> Option<Gated> {
        None
    }

    fn run(&self, call: &Call, site: &Site, _: &(dyn Fn(Launch) -> Launch + Send + Sync)) -> ToolOut {
        match self.0.call(&site.task, &call.name, &call.args, false) {
            Ok(text) => ToolOut { text, ..ToolOut::default() },
            Err(text) => ToolOut { text, error: true, ..ToolOut::default() },
        }
    }
}
