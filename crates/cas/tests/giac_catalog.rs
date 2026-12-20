//! Every CAS example of the catalog runs on real Giac: an answer, not an error, and not the
//! command handed back unevaluated (a sign Giac does not know it).
#![cfg(feature = "giac")]

use prisme_cas::{giac::Giac, Cas, Settings};
use prisme_ui::catalog::{Where, DOCS};

#[test]
fn every_catalog_example_runs() {
    let mut g = Giac::new();
    let mut bad = Vec::new();
    for d in DOCS.iter().filter(|d| d.at == Where::Cas) {
        match g.eval(d.example, Settings::default()) {
            Err(e) => bad.push(format!("{} -> {e}", d.example)),
            Ok(r) if r.to_lowercase().contains("error") => bad.push(format!("{} -> {r}", d.example)),
            Ok(r) if !d.args.is_empty() && r.starts_with(&format!("{}(", d.name)) => {
                bad.push(format!("{} -> unevaluated {r}", d.example))
            }
            Ok(_) => {}
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
