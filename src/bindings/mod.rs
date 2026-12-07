//! "Bindings" module: inventory, backup and (later) repair of DCS HOTAS bindings in Saved Games\DCS\Config\Input.
//! Independent from the displays module: it only shares the Saved Games folder, the theme and the dialogs.

pub mod devices;
pub mod lua_table;
pub mod press;
pub mod repair;
pub mod scan;
pub mod snapshot;
pub mod text;
pub mod ui;

use serde::{Deserialize, Serialize};

/// A game controller as Windows / DirectInput reports it. Neutral model (also meant for a future Falcon BMS bridge).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Device {
    pub name: String,
    /// "{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}" upper case
    pub guid: String,
    #[serde(default)]
    pub product: String,
}
