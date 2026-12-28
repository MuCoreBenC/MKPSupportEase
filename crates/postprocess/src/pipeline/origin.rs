//! 写阶段的行来源追踪。
//!
//! 硬闸要区分两类行：切片器原本的收尾行（闸 A：抬 Z 之后不许再下潜）与后处理
//! 自己插入/生成的行（校准块、收笔块、涂胶块、抬 Z 行……）。收尾被后处理改过之后，
//! 只靠行文本已经分不出来源，所以在行序列旁边并排记一份来源。
//!
//! `TailRaise` 表示**我们自己的安全抬高行**：校准块末尾的 `G1 X100 Y100 Z100`、
//! 收尾 hook 在低模型上补的 `G1 Z{safe_z} F1200`。闸 B 以最后一条 `TailRaise`
//! 为锚，检查它之后到文件末尾不许出现低于该高度的 Z —— 校准块内部的低位动作
//! （浮动 Z、画线高度）都在锚点之前，不参与判定。

/// 一行的来源。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineMeta {
    /// 切片器原始行（原地改过参数的行仍算原始行）。
    Slicer,
    /// 后处理插入/追加的行。
    Generated,
    /// 我们收尾时的安全抬高行；`z` 是抬高到的绝对 Z（mm）。
    TailRaise { z: f64 },
}

impl LineMeta {
    pub(crate) fn is_slicer(self) -> bool {
        matches!(self, LineMeta::Slicer)
    }
}

/// 带来源的行序列。`lines` 与 `meta` 恒等长。
#[derive(Clone, Debug)]
pub(crate) struct OutLines {
    lines: Vec<String>,
    meta: Vec<LineMeta>,
}

impl OutLines {
    /// 切片器原始行序列入容器：全部先记 `Slicer`。
    pub(crate) fn from_slicer(lines: Vec<String>) -> Self {
        let meta = vec![LineMeta::Slicer; lines.len()];
        Self { lines, meta }
    }

    /// 校验线序与来源等长（容器所有变更方法的收尾断言）。
    fn assert_aligned(&self) {
        debug_assert_eq!(
            self.lines.len(),
            self.meta.len(),
            "OutLines 的 lines 与 meta 长度必须一致"
        );
    }

    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    pub(crate) fn lines(&self) -> &[String] {
        &self.lines
    }

    pub(crate) fn meta(&self) -> &[LineMeta] {
        &self.meta
    }

    pub(crate) fn into_lines(self) -> Vec<String> {
        self.lines
    }

    /// 在 `at` 处插入一段后处理生成的行（全部标 `Generated`），返回新行区间。
    pub(crate) fn splice_generated(
        &mut self,
        at: usize,
        block: Vec<String>,
    ) -> std::ops::Range<usize> {
        let at = at.min(self.lines.len());
        let len = block.len();
        self.lines.splice(at..at, block);
        self.meta
            .splice(at..at, std::iter::repeat_n(LineMeta::Generated, len));
        self.assert_aligned();
        at..at + len
    }

    /// 在 `at` 处插入一行 `TailRaise`（我们自己的安全抬高行），返回该行下标。
    pub(crate) fn insert_tail_raise(&mut self, at: usize, line: String, z: f64) -> usize {
        let at = at.min(self.lines.len());
        self.lines.insert(at, line);
        self.meta.insert(at, LineMeta::TailRaise { z });
        self.assert_aligned();
        at
    }

    /// 把已有的一行登记为 `TailRaise`。
    #[allow(dead_code)]
    pub(crate) fn register_tail_raise(&mut self, idx: usize, z: f64) {
        if let Some(meta) = self.meta.get_mut(idx) {
            *meta = LineMeta::TailRaise { z };
        }
        self.assert_aligned();
    }

    /// 删除 `range` 区间内的行。
    pub(crate) fn delete_range(&mut self, range: std::ops::Range<usize>) {
        let start = range.start.min(self.lines.len());
        let end = range.end.min(self.lines.len());
        if start < end {
            self.lines.drain(start..end);
            self.meta.drain(start..end);
        }
        self.assert_aligned();
    }

    /// 按行与来源过滤，保留的行连同来源一起留下。
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&str, LineMeta) -> bool) {
        let mut lines = Vec::with_capacity(self.lines.len());
        let mut meta = Vec::with_capacity(self.meta.len());
        for (line, tag) in self.lines.drain(..).zip(self.meta.drain(..)) {
            if keep(&line, tag) {
                lines.push(line);
                meta.push(tag);
            }
        }
        debug_assert_eq!(lines.len(), meta.len());
        self.lines = lines;
        self.meta = meta;
        self.assert_aligned();
    }

    /// 整体换掉文本、保留来源（用于只改文本、不改行数的成批重写）。
    pub(crate) fn replace_texts(&mut self, texts: Vec<String>) {
        debug_assert_eq!(
            texts.len(),
            self.lines.len(),
            "replace_texts 只允许同长度替换"
        );
        self.lines = texts;
        self.assert_aligned();
    }

    /// 拆成文本与来源两列（给需要原地改文本的调用方，例如 `marks::finalize`）。
    pub(crate) fn into_parts(self) -> (Vec<String>, Vec<LineMeta>) {
        (self.lines, self.meta)
    }

    /// 从文本与来源两列重建（要求等长）。
    pub(crate) fn from_parts(lines: Vec<String>, meta: Vec<LineMeta>) -> Self {
        assert_eq!(
            lines.len(),
            meta.len(),
            "OutLines 的 lines 与 meta 长度必须一致"
        );
        Self { lines, meta }
    }

    /// 在 `at` 处插入一行 `Generated`，返回该行下标。
    pub(crate) fn insert_generated(&mut self, at: usize, line: String) -> usize {
        let at = at.min(self.lines.len());
        self.lines.insert(at, line);
        self.meta.insert(at, LineMeta::Generated);
        self.assert_aligned();
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn from_slicer_marks_every_line_as_slicer() {
        let out = OutLines::from_slicer(lines(&["G1 X1", "G1 Z2"]));
        assert!(out.meta().iter().all(|m| *m == LineMeta::Slicer));
    }

    #[test]
    fn splice_generated_keeps_meta_aligned_and_returns_range() {
        let mut out = OutLines::from_slicer(lines(&["A", "D"]));
        let range = out.splice_generated(1, lines(&["B", "C"]));
        assert_eq!(range, 1..3);
        assert_eq!(out.lines(), lines(&["A", "B", "C", "D"]).as_slice());
        assert_eq!(
            out.meta(),
            &[
                LineMeta::Slicer,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Slicer
            ]
        );
    }

    #[test]
    fn tail_raise_and_delete_keep_alignment() {
        let mut out = OutLines::from_slicer(lines(&["A", "B", "C"]));
        let at = out.insert_tail_raise(2, "G1 Z100".to_string(), 100.0);
        assert_eq!(at, 2);
        assert_eq!(out.meta()[2], LineMeta::TailRaise { z: 100.0 });
        out.delete_range(0..1);
        assert_eq!(out.lines(), lines(&["B", "G1 Z100", "C"]).as_slice());
        assert_eq!(out.meta()[0], LineMeta::Slicer);
        assert_eq!(out.meta()[1], LineMeta::TailRaise { z: 100.0 });
        assert_eq!(out.meta()[2], LineMeta::Slicer);
    }

    #[test]
    fn retain_and_replace_preserve_origin() {
        let mut out = OutLines::from_slicer(lines(&["A", "B"]));
        out.splice_generated(1, lines(&["G"]));
        out.retain(|line, _| line != "B");
        assert_eq!(out.lines(), lines(&["A", "G"]).as_slice());
        assert_eq!(out.meta(), &[LineMeta::Slicer, LineMeta::Generated]);
        out.replace_texts(lines(&["A2", "G2"]));
        assert_eq!(out.meta(), &[LineMeta::Slicer, LineMeta::Generated]);
    }
}
