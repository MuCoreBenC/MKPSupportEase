/**
 * 客户端自身的结构能力声明（统一解析器输入的一部分）。
 *
 * 这一份是构建侧事实，不由用户填写、也不从数据源猜。它必须与 Rust 侧的
 * `SUPPORTED_SIGNATURES` / 结构规则表保持同步 —— 新增一代结构时同时改这三处。
 *
 * 预设页单独下载与首页套餐下载共用这一个常量，避免两处各写一份而漂移。
 */
export const CLIENT_ASSET_CAPABILITIES = {
  /** 能读懂的结构版本：对应 presets/structure-signatures.toml 登记的世代 */
  supportedSchemaVersions: [1, 2] as number[],
  /** 已实现的可选能力（结构版本之外的分支逻辑） */
  capabilities: [] as string[],
}
