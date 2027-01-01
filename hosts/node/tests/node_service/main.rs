mod a_face_is_a_picture_file_and_the_one_behind_a_companion_sets_it;
mod a_picture_face_asks_artifacts_read_and_taints_no_person_row;
#[path = "../node_suite_e/fleet_cache_list_and_make_room_host.rs"]
mod fleet_cache_list_and_make_room_host;
mod fleet_change_who_takes_work_host;
mod fleet_pool_account_and_card;
mod fleet_pool_return_and_reconnect;
mod rented_scope;
mod ws_rpc_forms;

use serde_json::Value;

fn face_of<'a>(who: &'a Value, person: &Value) -> Option<&'a Value> {
    who["faces"]
        .as_array()
        .expect("faces array")
        .iter()
        .find(|pair| &pair[0] == person)
        .map(|pair| &pair[1])
}
