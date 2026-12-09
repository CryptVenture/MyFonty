//! `myfonty licenses`: the licence catalog of myfonty-core (the same list the desktop drop-down shows).

use super::{print_json, print_out};
use crate::cli::LicensesArgs;
use crate::error::CliError;

pub fn run(args: LicensesArgs) -> Result<(), CliError> {
    let options = myfonty_core::license_options();
    if args.json {
        return print_json(&options);
    }
    let mut out = String::new();
    for o in &options {
        let choice = o.choice.map_or(String::new(), |c| {
            serde_json::to_value(c)
                .ok()
                .and_then(|v| v.as_str().map(|s| format!("  --package-license {s}")))
                .unwrap_or_default()
        });
        out.push_str(&format!(
            "{:<12} {}{}{choice}\n",
            o.id,
            o.label,
            if o.spdx.is_some() { format!(" [{}]", o.spdx.as_deref().unwrap_or_default()) } else { String::new() }
        ));
    }
    print_out(&out)
}
