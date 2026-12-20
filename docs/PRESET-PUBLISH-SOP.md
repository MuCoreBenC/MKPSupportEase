# 预设发布 SOP（只发预设，不合并 main）

适用：本次只发布预设数据（含新参数 `glue_small_area_dwell_seconds` / `glue_small_area_dwell_max_length`、参数布局与工作台校验修复），**不发布软件、不改客户端版本、不合并 main**。

## 版本口径

- 客户端版本保持 `version.toml = 0.0.20-preview.7`，发布预设不动客户端版本。
- 预设批次版本只有**正式发布 `preset:publish`** 才封版并写入账本 `publish-tag.json`；`presets generate` / 改参数 / 改文案只刷新工作内容，**不推进版本号、不新增正式发布条目**（`generate/reconcile` 不再私自追加 `assetReleases`）。
- 统一派生（`workbench::app::release_state`）：已封版历史只认账本 entries + latestTag；未发布的草稿沿用当前号；下一号只按当前系列最大号严格 +1，绝不回退、绝不复用已封版号。
- 账本与目录必须同号：发布事务分配的 Tag 会同时写入账本和新追加的 `assetReleases`；同 Tag 异内容直接拒绝发布（禁止覆盖）。
- 发布只允许在功能分支上做；脚本会断言 feature branch、禁止 main、禁止 force push。

## 发布前检查

1. `git status` 干净，源码已提交并推送到 `origin`（本分支）。
2. `cargo clippy -p mkp-support-ease --all-targets -- -D warnings` 通过（pre-push 闸会跑）。
3. `cargo test -p mkpse-preset` 与 `cargo test -p mkp-support-ease --lib presetdata::registry` 通过（注册表/layout 一致性）。
4. `npm run preset:publish` 预演通过：只读检查 4 步 + 待生成差异 + 远端状态。

## 正式发布

```bash
npm run preset:publish -- --confirm
```

脚本依次完成：生成预设产物 → 只读检查 → 发布事务（审计/账本/提交）→ 发布后验收 → 快进推送当前功能分支到 `origin` + `gitee`。

## 发布后验收

1. `preset-data/production/publish-tag.json` 的 `latestTag` 为本次发布新号，`entries` 末尾新增该批次与内容 SHA。
2. 当前预设发布流程**不创建/推送 Git tag**；身份以账本条目 + 内容 SHA 为准（`pre-push` 注释亦说明 preset tag 不在本流程中使用）。
3. `npm run preset:publish` 预演再次运行，远端状态 origin/gitee 均为 `same`。
4. 客户端拉取预设后，参数台可见两个新参数（擦料 → 涂胶参数），不再出现「参数没有被任何 section 收下」红字。
5. 默认 `glue_small_area_dwell_seconds = 0`，产物不产生 `G4 P… ; 小面积低位停留`；设为 0.1/0.5 才生效。

## 故障与回滚

- 任一步失败脚本会停并指出环节，不自动改生成物凑绿；按输出修完从确认步骤重跑。
- 账本中已封版的条目不允许重打/覆盖；若内容错误，发布下一个序号（`preset-v0.0.20.3`）纠正，不要手改账本。
- 本 SOP 不发布软件；软件发版走 `npm run ship` 与 main 合并流程，另行处理。
