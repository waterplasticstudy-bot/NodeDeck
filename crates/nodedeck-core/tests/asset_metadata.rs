use nodedeck_core::config_store::{clear_primary_binding, promote_primary_binding};
use nodedeck_domain::model::AppConfig;
use nodedeck_domain::node_pool::normalize_node_pool;
use serde_json::json;

#[test]
fn swapping_primary_keeps_asset_details_with_the_physical_machine() {
    let mut cfg: AppConfig = serde_json::from_value(json!({
        "host": "198.51.100.10",
        "assetDetails": { "cpuCores": 2, "quotaUnit": "GB" },
        "primaryNodeMetadata": { "assetDetails": { "cpuCores": 1 } },
        "unrelatedSetting": "keep",
        "natNodes": [{
            "id": "secondary", "nodeRole": "vps", "publicIp": "203.0.113.10",
            "assetDetails": { "cpuCores": 4 }
        }]
    })).unwrap();

    let demoted_id = promote_primary_binding(&mut cfg, "secondary").unwrap().unwrap();
    let pool = normalize_node_pool(&cfg);
    assert_eq!(pool[0].host, "203.0.113.10");
    assert_eq!(pool[0].asset_details.as_ref().unwrap()["cpuCores"], 4);
    assert_eq!(pool[1].host, "198.51.100.10");
    assert_eq!(pool[1].asset_details.as_ref().unwrap()["cpuCores"], 2);

    promote_primary_binding(&mut cfg, &demoted_id).unwrap();
    assert_eq!(normalize_node_pool(&cfg)[0].asset_details.as_ref().unwrap()["cpuCores"], 2);
    assert_eq!(cfg.extra["unrelatedSetting"], "keep");

    clear_primary_binding(&mut cfg);
    assert!(!cfg.extra.contains_key("assetDetails"));
    assert_eq!(cfg.extra["unrelatedSetting"], "keep");
}

#[test]
fn promoting_a_legacy_machine_clears_previous_primary_asset_details() {
    let mut cfg: AppConfig = serde_json::from_value(json!({
        "host": "198.51.100.10",
        "assetDetails": { "cpuCores": 2 },
        "natNodes": [{
            "id": "legacy", "nodeRole": "vps", "publicIp": "203.0.113.10"
        }]
    })).unwrap();
    promote_primary_binding(&mut cfg, "legacy").unwrap();
    assert!(normalize_node_pool(&cfg)[0].asset_details.is_none());
    assert_eq!(normalize_node_pool(&cfg)[1].asset_details.as_ref().unwrap()["cpuCores"], 2);
}

#[test]
fn swapping_primary_preserves_reset_day_and_remaps_fleet_layout() {
    let mut cfg: AppConfig = serde_json::from_value(json!({
        "host": "198.51.100.10",
        "trafficResetDay": 5,
        "uiFleetOrder": ["secondary", "vps_main"],
        "uiFleetCardSpans": { "vps_main": "wide", "secondary": "normal" },
        "natNodes": [{
            "id": "secondary", "nodeRole": "vps", "publicIp": "203.0.113.10",
            "trafficResetDay": 20
        }]
    })).unwrap();

    let demoted = promote_primary_binding(&mut cfg, "secondary").unwrap().unwrap();
    let pool = normalize_node_pool(&cfg);
    assert_eq!(pool[0].traffic_reset_day, Some(20));
    assert_eq!(pool[1].traffic_reset_day, Some(5));
    assert_eq!(cfg.ui_fleet_order, vec!["vps_main", demoted.as_str()]);
    assert_eq!(cfg.ui_fleet_card_spans.get("vps_main").map(String::as_str), Some("normal"));
    assert_eq!(cfg.ui_fleet_card_spans.get(&demoted).map(String::as_str), Some("wide"));
}
