//! The addons, to add, turn off or remove: `Addons.kt`.

use crate::app::Glue;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Page {
    /// None while they're on their way.
    addons: Option<Vec<Addon>>,
    /// One is being added, or changed.
    busy: bool,
    problem: Option<String>,
    /// How many were added since the page was opened, so that its field can be emptied.
    link: String,
}

#[derive(Serialize)]
struct Addon {
    id: String,
    name: String,
    host: String,
    description: String,
    logo: Option<String>,
    problem: Option<String>,
    enabled: bool,
    /// Cinemeta comes with BackRow, so it can be turned off but not removed.
    removable: bool,
    supplies_video: bool,
}

/// None while the page is closed.
pub fn shows(app: &Glue) -> Option<Page> {
    let managing = app.browse.managing.as_ref()?;
    let addons = managing.addons.as_ref();
    Some(Page {
        addons: addons.map(|addons| {
            let addon = |addon: &crate::addons::AddonInfo| Addon {
                id: addon.id.clone(),
                name: addon.name.clone(),
                host: if addon.built_in {
                    "Comes with BackRow".into()
                } else {
                    addon.host.clone()
                },
                description: addon.description.clone(),
                logo: addon.logo.clone(),
                problem: addon.problem.clone(),
                enabled: addon.enabled,
                removable: !addon.built_in,
                supplies_video: addon.has_streams,
            };
            addons.iter().map(addon).collect()
        }),
        busy: managing.busy,
        problem: managing.problem.clone(),
        link: managing.link.text.clone(),
    })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Open,
    Close,
    Add { link: String },
    Remove { id: String },
    Use { id: String, on: bool },
}

pub fn take(app: &mut Glue, command: Command) {
    let browse = &mut app.browse;
    match command {
        Command::Open => browse.manage(),
        Command::Close => browse.managing = None,
        Command::Add { link } => {
            if let Some(managing) = &mut browse.managing {
                managing.link.replace_text(link.trim());
                browse.add_addon();
            }
        }
        Command::Remove { id } => browse.remove_addon(id),
        Command::Use { id, on } => browse.set_addon(id, on),
    }
}
