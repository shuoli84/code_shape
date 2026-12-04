---
name: code-shape
description: >-
  Analyze Rust and C++ repository structural balance, generate 2D architectural
  diagrams (tower, city treemap, polyhedron convex hull in SVG/PNG), and detect
  whether code changes caused structural degradation (improved / stable /
  degraded). Use when auditing a Rust, C++, or hybrid Rust+C++ codebase,
  planning refactors, checking PR/edit impact before and after coding, or
  locating god modules, fat endpoints, dependency cycles, cross-group mutual
  couplings, complexity hotspots, unsafe clusters, or untested modules.
---

# `code-shape` — Rust / C++ 代码结构均衡分析与防劣化检测

使用本地 CLI `code-shape` 对 Rust（单 Crate / Cargo Workspace）、C++（CMake / ROS `package.xml` / 通用目录）以及 Rust + C++ 混合仓库进行静态结构剖析，输出高信息密度的结构化报告（JSON / Markdown）与三张零遮挡 2D 视图（`tower`、`city`、`polyhedron` 的 SVG/PNG），用于判断代码改动是否导致架构劣化。

## 前置检查

确认全局命令 `code-shape` 可用：

```bash
code-shape --version
```

## 标准防劣化工作流（Before → Edit → Compare）

在进行较大功能开发或重构时，按以下四步闭环自检：

1. **改动前采集基线**（将输出写入临时目录或仓库外的 scratch 目录，避免污染 git 工作区）：
   ```bash
   code-shape analyze <REPO_PATH> --out-dir <WORK_DIR>/before --image-format png
   ```
   将生成 `report.json`、`report.md` 及 `tower.png`、`city.png`、`polyhedron.png`。

2. **执行代码修改与常规单测**。

3. **改动后对比基线并判定是否劣化**：
   ```bash
   code-shape compare <WORK_DIR>/before/report.json <REPO_PATH> \
     --json \
     --out-dir <WORK_DIR>/after \
     --image-format png \
     --fail-on-degraded
   ```
   - 退出码 `0`：结构改善（`improved`）或稳定（`stable`）。
   - 退出码 `2`：判定发生结构劣化（`degraded`）。
   - 退出码 `1`：路径无效、未发现受支持的 Rust/C++ 源文件或基线 JSON 解析失败。

4. **基于报告与 2D 图进行决策与修复**：
   - 先读取 JSON 中的 `verdict`、`verdict_reasons`、`deltas`、`added_findings` 与 `node_regressions`（均包含精确 `file_path`）。
   - 若涉及多模块耦合或体量失衡，用图像读取工具直接检视 `<WORK_DIR>/after/` 下的 `city.png`（看体量与测试色带）、`tower.png`（看分层深度与重心偏心率）、`polyhedron.png`（看晶簇凸包与依赖密度）。
   - 若判定为 `degraded`，优先消除新增循环依赖、跨域双向耦合、胖接口膨胀或超长函数回归，再重新运行 `compare` 直至 `degraded == false`。

## 常用命令速查

### 1. 单次结构体检（输出报告 + 2D 图）
```bash
# 终端输出精简 JSON（最省 Token）
code-shape analyze <REPO_PATH> --json

# 终端输出 Markdown 报告，同时落盘 report.json / report.md / 6 份 SVG+PNG
code-shape analyze <REPO_PATH> --format markdown --out-dir <OUT_DIR> --image-format both
```

### 2. 单独渲染指定 2D 视图
```bash
# 仅渲染代码城市（按测试覆盖染色，工程蓝图浅色主题，2x Retina PNG）
code-shape render <REPO_PATH> \
  --mode city \
  --format png \
  --lens test \
  --theme blueprint-indigo \
  --scale 2 \
  --out-dir <OUT_DIR>
```
可选参数：
- `--lang`：`auto`（默认，自动全语言混合扫描 Rust + C++） | `rust` | `cpp`
- `-e` / `--exclude <PATTERN>`：排除匹配的相对目录前缀、目录名或 glob（可重复传入，如 `--exclude src/include/rapidjson --exclude '*.pb.cc'`）
- `--mode`：`all`（默认） | `tower` | `city` | `polyhedron`
- `--lens`：`volume`（体量，默认） | `coupling`（耦合） | `complexity`（复杂度） | `test`（测试）
- `--theme`：`slate-cyan`（默认深色） | `blueprint-indigo`（浅色蓝图） | `carbon-rust`（炭黑暖橙）
- `--no-fold`：展开所有同目录健康薄接口；`--no-edges`：隐藏依赖连线

### 3. 双目录或双 JSON 对比
```bash
# 直接对比两个 git worktree 目录（或两份历史 report.json）
code-shape compare <BEFORE_JSON_OR_DIR> <AFTER_JSON_OR_DIR> --format markdown
```

## 深入参考

需要查阅 `report.json` / `diff.json` 完整字段定义、8 类失衡诊断码及修复建议、以及 3 张 2D 图的视觉判读方法时，阅读 [report_schema.md](./references/report_schema.md)。
