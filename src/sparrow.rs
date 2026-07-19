// DTF Layout fork — brief §6 task 2.4.
//
// Diverges from upstream sparroWASM in exactly three ways:
//
//  1. TIME: takes `explore_secs` and gives exploration 100% of it; compression
//     is Duration::ZERO. Upstream's single `time_limit` was split 80/20
//     (DEFAULT_EXPLORE_TIME_RATIO), which is the `-t` trap the brief's §11
//     warns about. Config decided in §6: `-e 15 -c 0` — compression bought
//     +0.073% / +0.000% in three measurements (§4.3).
//  2. THREADS: none. Built without `+atomics`, without wasm-bindgen-rayon,
//     against the dtflayout/sparrow fork whose separator iterates workers
//     sequentially. n_workers=1 is passed to the config for honesty, but the
//     sequential loop is what makes it true. Cost measured at 0.9" (§4.10).
//  3. OUTPUT: posts the solution as jagua-rs's ExtSPSolution JSON
//     (strip_width + per-item transformations), not an SVG. `strip_width`
//     IS the film length — the number task 2.5 verifies against 98.54".
//
// Everything else (logger, terminator timeout, panic hook) is upstream's.

use crate::status::Status;

use crate::logger;
use anyhow::Context;
use jagua_rs::io::import::Importer;
use jagua_rs::probs::spp::io::ext_repr::ExtSPInstance;
use log::{Level, info, log};
use rand::SeedableRng;
use rand_xoshiro::Xoshiro256PlusPlus;
use serde_wasm_bindgen::from_value;
use sparrow::config::*;
use sparrow::optimizer::optimize;
use sparrow::util::listener::DummySolListener;
use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = postMessage)]
    fn post_message_object_to_js(val: &JsValue);
}

/// Run sparrow strip packing, single-threaded, exploration only.
///
/// * `json_input`   – ExtSPInstance JSON string (same schema as the corpus files)
/// * `explore_secs` – full time budget, all of it exploration (`-e N -c 0`)
/// * `seed`         – RNG seed. Pass a fixed value: Quick Store stores final
///                    positions and never re-runs the nester at print time.
///
/// Posts `{ type: "finished", solution: <ExtSPSolution JSON>, strip_width: f32 }`.
#[wasm_bindgen]
pub fn run_sparrow_strip(
    json_input: JsValue,
    explore_secs: u64,
    seed: u64,
) -> Result<(), JsValue> {
    log!(Level::Info, "[DTF] sparrow strip run: {}s explore, 0s compress, seed {}", explore_secs, seed);

    let mut config = DEFAULT_SPARROW_CONFIG;

    let json_str: String = match from_value(json_input) {
        Ok(val) => val,
        Err(e) => {
            log!(Level::Error, "Error deserializing JSON input: {}", e);
            return Ok(());
        }
    };

    // -e N -c 0. NEVER the 80/20 split (brief §11).
    config.expl_cfg.time_limit = Duration::from_secs(explore_secs);
    config.cmpr_cfg.time_limit = Duration::ZERO;

    // Sequential in the sparrow fork regardless; keep the config honest.
    config.expl_cfg.separator_config.n_workers = 1;
    config.cmpr_cfg.separator_config.n_workers = 1;

    let rng = Xoshiro256PlusPlus::seed_from_u64(seed);

    let ext_sp_instance: ExtSPInstance = serde_json::from_str(&json_str)
        .context("not a valid strip packing instance (ExtSPInstance)")
        .unwrap();

    let importer = Importer::new(
        config.cde_config,
        config.poly_simpl_tolerance,
        config.min_item_separation, // stays None — separation lives in the tracer (§4.15)
        config.narrow_concavity_cutoff_ratio,
    );
    let instance = jagua_rs::probs::spp::io::import(&importer, &ext_sp_instance).unwrap();

    info!(
        "[DTF] loaded instance {} with #{} items",
        ext_sp_instance.name,
        instance.total_item_qty()
    );

    let epoch = jagua_rs::Instant::now();
    let mut wasm_terminator = crate::terminator::WasmTerminator::new();

    let sol = optimize(
        instance.clone(),
        rng,
        &mut DummySolListener,
        &mut wasm_terminator,
        &config.expl_cfg,
        &config.cmpr_cfg,
    );

    logger::flush_logs();

    let ext_sol = jagua_rs::probs::spp::io::export(&instance, &sol, epoch);
    let sol_json = serde_json::to_string(&ext_sol).unwrap();

    let final_obj = js_sys::Object::new();
    js_sys::Reflect::set(
        &final_obj,
        &JsValue::from_str("type"),
        &JsValue::from_str(&Status::Finished.to_string()),
    )
    .unwrap();
    js_sys::Reflect::set(
        &final_obj,
        &JsValue::from_str("solution"),
        &JsValue::from_str(&sol_json),
    )
    .unwrap();
    js_sys::Reflect::set(
        &final_obj,
        &JsValue::from_str("strip_width"),
        &JsValue::from_f64(ext_sol.strip_width as f64),
    )
    .unwrap();
    post_message_object_to_js(&final_obj);

    Ok(())
}
