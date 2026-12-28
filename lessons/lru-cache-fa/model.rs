//! LRU cache model. The shipped implementation lives in
//! `viz_player::lru::LruModel` (deterministic 240-request trace, 8 keys,
//! 3-key hot set; capacity + locality controls) so the phone player, the
//! CLI checker and the tests all evaluate the identical code. Reference
//! gates: hits+misses = 240, capacity 8 => 0 evictions, challenge
//! (hitRate >= 70) reachable at capacity 6 / locality 90.
pub use viz_player::lru::LruModel as Model;
