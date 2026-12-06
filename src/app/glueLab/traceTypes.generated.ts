/*
 * 由 `npm run gen:trace-types` 从 Rust 契约生成，勿手改。
 * 真值源：crates/postprocess/src/pipeline/trace.rs + progress.rs。
 */

export const TRACE_SCHEMA_VERSION = 1 as const

export const TRACE_EVENT_EXTRA_FIELDS = ["pass","stage","input_range","output_range","layer_indices","feature_ids","annotation_ids","operations","geometry_refs","reason"] as const

export const TRACE_OPERATION_TYPES = ["keep","delete","insert","replace"] as const

export const TRACE_EVENT_IDS = ["delete_wipe/wipe","delete_wipe/marks","edge_band/edge","glue_block/groups","glue_block/emit","model_iface/merge","pass2/insert_bottom_glue","pass2/insert_disk_wipe"] as const

export const PIPELINE_STEP_IDS = ["input","config","machine-detect","parse","support","collision","calib-check","pass1","pass2","calibration","write","printtime"] as const

export type TraceEventExtraField = (typeof TRACE_EVENT_EXTRA_FIELDS)[number]
export type TraceOperationType = (typeof TRACE_OPERATION_TYPES)[number]
export type TraceEventId = (typeof TRACE_EVENT_IDS)[number]
export type PipelineStepId = (typeof PIPELINE_STEP_IDS)[number]
