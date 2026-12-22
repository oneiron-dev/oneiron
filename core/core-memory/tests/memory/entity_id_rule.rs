//! Need SLATE-CR-6: the id of an entity from its kind and its origin is ONE pure function of the contract
//! (`core_rows::memory::entity_id`, named again by `core_pack_api::rows`), the one Memory's put uses, so a pack
//! finds an entity by its origin without spelling the rule again.
