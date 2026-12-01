use super::*;

#[test]
fn the_saving_is_the_share_of_the_cold_time_and_the_median_ignores_one_slow_run() {
	assert!((faster(100.0, 70.0).unwrap() - 0.3).abs() < 1e-9);
	assert_eq!(faster(0.0, 5.0), None);
	let value = summary(&[100.0, 400.0, 110.0], &[60.0, 55.0, 300.0], &CloneSupport::Supported);
	assert_eq!(value["coldMedianSeconds"], 110.0);
	assert_eq!(value["warmMedianSeconds"], 60.0);
	assert_eq!(value["fasterPct"], 45.5);
	assert_eq!(value["warmShips"], true);
	assert_eq!(value["clone"], json!({"supported": true}));
}

#[test]
fn a_saving_under_thirty_percent_does_not_ship_and_a_missing_clone_leaves_only_the_cold_case() {
	let value = summary(&[100.0], &[80.0], &CloneSupport::Supported);
	assert_eq!((value["fasterPct"].clone(), value["warmShips"].clone()), (json!(20.0), json!(false)));
	let value = summary(&[90.0, 100.0], &[], &CloneSupport::Unsupported("Invalid cross-device link".to_owned()));
	assert_eq!(value["coldMedianSeconds"], 95.0);
	assert!(value["warmMedianSeconds"].is_null() && value["fasterPct"].is_null() && value["speedup"].is_null());
	assert_eq!(value["warmShips"], false);
	assert_eq!(value["clone"], json!({"supported": false, "reason": "Invalid cross-device link"}));
}

#[test]
fn a_windows_path_names_its_drive() {
	assert_eq!(drive_letter("d:/work/x"), Some('D'));
	assert_eq!(drive_letter("C:\\Users"), Some('C'));
	assert_eq!(drive_letter("/home/x"), None);
	assert_eq!(drive_letter("1:/x"), None);
}
