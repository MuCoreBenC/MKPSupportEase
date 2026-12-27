/**
 * 「这一份文件归哪一页」—— 只此一处的一张前缀表。
 *
 * 「未保存改动」的左清单里，主标题写文件名、副标题写页面名（作者 2026-12-05）。
 * 判据是**相对预设根的路径**，与后端 `file_of` 给字段行落点是同一组事实；
 * 这里只负责把它翻成人话，不猜、不算业务。
 */

const RULES: ReadonlyArray<readonly [RegExp, string]> = [
  [/^registry\/param_registry\.toml$/, '参数台'],
  [/^machines\//, '机型与版本'],
  [/^bundles\.toml$/, '套餐'],
  [/^assets\.toml$/, '资产库'],
  [/^assets\//, '资产库'],
  [/^client-defaults\.toml$/, '默认配置'],
  [/^delivery\//, '生成与发布'],
  [/\.anno\.json$/, '标注台'],
]

/** 认不出来就返回 `null`（界面照实写「预设文件」，不硬凑一个页名） */
export function pageOf(rel: string): string | null {
  for (const [re, name] of RULES) {
    if (re.test(rel)) return name
  }
  return null
}

/** 清单主标题只写文件名，整条路径放悬停说明 */
export function fileNameOf(rel: string): string {
  const at = rel.lastIndexOf('/')
  return at < 0 ? rel : rel.slice(at + 1)
}
