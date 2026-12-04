# code-shape

面向 AI 编程与工程团队的 **Rust / C++ 仓库 2D 结构均衡分析与防劣化检测 CLI**。

`code-shape` 通过静态分析 Rust（单 Crate / Cargo Workspace）、C++（CMake / ROS `package.xml` / 通用目录）以及 Rust + C++ 混合仓库，将代码架构量化为 **0–100 分的四维均衡评分**，自动定位结构失衡热点，并输出三张零遮挡 2D 架构视图（SVG / PNG）。它特别适合放在 **改代码前采集基线 → 改代码 → 改后自动对比** 的闭环中，在 PR 或 AI Agent 提交前及时拦截架构劣化。

---

## 这个工具能做什么

1. **四维结构均衡量化（0–100 分）**
   - **核心体量（32%）**：通过核心模块与顶层分组的 Gini 系数评估体量分布，识别单模块过度膨胀。
   - **依赖耦合（33%）**：构建内部依赖有向图，检测循环依赖（SCC）、跨域双向耦合及高扇入底层反向依赖。
   - **内部复杂（18%）**：统计单函数有效代码行数、控制流分支复杂度及非安全底层操作（Rust `unsafe` / C++ 裸指针分配与强转等）。
   - **测试覆盖（17%）**：关联内联单测、外置 `tests/` 与 C++ `*_test.cpp`，统计测试占比与测试文件覆盖面。
2. **区分架构角色，避免误伤良性拆分**
   - 自动识别 `core`（核心骨架）、`wiring`（`main.rs` / `lib.rs` / `mod.rs` 等装配入口）、`thin_endpoint`（健康的单接口单文件，默认折叠为簇）与 `fat_endpoint`（塞入过重逻辑的超标接口，直接告警）。
3. **自动诊断 8 类架构失衡热点**
   - `god_module`（上帝模块）
   - `fat_endpoint`（异常膨胀接口）
   - `dependency_cycle`（循环依赖）
   - `mutual_group_coupling`（跨域双向耦合）
   - `unstable_foundation`（不稳定底层）
   - `complexity_hotspot`（超长函数或高分支复杂度热点）
   - `unsafe_cluster`（非安全操作过度集中）
   - `untested_module`（缺少测试覆盖的核心模块或分组）
4. **三张零遮挡 2D 架构视图（SVG / PNG）**
   - **分层塔（`tower`）**：同心扇区靶盘，看分层深度、分组占比与核心重心偏心率。
   - **代码城市（`city`）**：嵌套矩形树图，看模块体量分布与顶部测试覆盖色带。
   - **多面体晶格（`polyhedron`）**：力导向凸包图，看业务域边界清晰度与跨组依赖密度。
5. **改动前后防劣化门禁（`compare`）**
   - 对比改动前后的评分、拓扑与诊断项，输出 `improved` / `stable` / `degraded` 结论；配合 `--fail-on-degraded` 可在劣化时返回退出码 `2`，直接接入 CI 或 AI Agent 自检流程。

---

## 直观示例：分析 `code_shape` 自身仓库

在本仓库根目录运行一次体检与渲染：

```bash
code-shape analyze . --out-dir docs/assets --image-format png
```

### 终端报告输出

```text
=== code_shape 仓库结构均衡报告 ===
仓库名称 : code_shape (/Volumes/developer/code_shape)
语言类型 : rust
代码规模 : 8830 生产行 / 3071 测试行 / 40 文件 (折叠后 38 节点) / 5 分组
角色分布 : 核心骨架 29 / 健康薄接口 3 (折叠为 1 簇) / 异常胖接口 0
拓扑特征 : 最大深度 Layer 11 / 循环依赖环 0 组 / 跨域双向耦合 0 对
--- 四维均衡评分 (0 - 100) ---
综合均衡得分 : 82.7
  1. 体量均衡 : 61.9 (核心 Gini = 0.356, 分组 Gini = 0.419)
  2. 耦合均衡 : 88.1
  3. 复杂均衡 : 93.7
  4. 测试均衡 : 100.0 (测试占比 25.8%，已关联测试文件 34/40)
2D 形态指标  : 核心重心偏心率 18.5% (5 组弦) | 街区 5 个 | 晶格饱满度 90% (5 组凸包)
诊断结论 : 未发现显著结构失衡热点，整体形态稳固均衡。
```

### 评分与分组拆解

| 维度 | 权重 | 本仓库得分 | 解读 |
| :--- | :---: | :---: | :--- |
| **综合均衡** | 100% | **82.7** | 整体形态稳固均衡，无失衡告警 |
| 核心体量 | 32% | 61.9 | `infrastructure` 承载多语言解析与 SVG 渲染，体量占近一半（分组 Gini = `0.419`），是唯一主要扣分项 |
| 依赖耦合 | 33% | 88.1 | 循环依赖 **0 组**，跨域双向耦合 **0 对**，严格保持单向依赖层次 |
| 内部复杂 | 18% | 93.7 | 无超长函数热点，`unsafe` 计数为 **0** |
| 测试覆盖 | 17% | 100.0 | 测试代码 `3071` 行（占总代码 `25.8%`），`34 / 40` 个生产文件已关联测试 |

本仓库按 Clean Architecture 拆分为 5 个顶层分组：

| 分组 | 文件数 | 生产代码行 | 体量占比 | 测试代码行 | 职责 |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `infrastructure` | 13 | 4366 | 49.4% | 780 | Rust/C++ 扫描解析器、路径排除与 SVG/PNG 渲染 |
| `domain` | 10 | 2793 | 31.6% | 866 | 依赖图、拓扑分析、均衡评分、角色分类与 2D 布局算法 |
| `application` | 9 | 1124 | 12.7% | 861 | 用例编排、端口定义与结构化报告 DTO/格式化 |
| `view` | 6 | 518 | 5.9% | 564 | CLI 参数定义与 3 个独立子命令（自动折叠为 1 个健康薄接口簇） |
| `entry` | 2 | 29 | 0.3% | 0 | `main.rs` 与 `lib.rs` 装配入口 |

### 生成的三张 2D 结构视图

#### 1. 2D 分层塔（`tower.png`）
内环为无内部依赖的底层（`Layer 0`），越向外层级越高；圆心靶点标示核心重心偏心率（本仓库 `18.5%`），可见 `infrastructure`（49%）、`domain`（32%）、`application`（13%）、`view`（6%）四层呈清晰扇区分布，且无橙/红色失衡警示弧块。

![code_shape 2D 分层塔](docs/assets/tower.png)

#### 2. 2D 代码城市（`city.png`）
每个大框代表一个顶层分组街区，矩形面积对应文件代码行数，块顶部亮色横条表示测试覆盖情况。可以一眼看出 `infrastructure` 中的扫描/解析模块体量较大，而 `view` 下的 3 个 CLI 子命令被自动折叠为健康的薄接口簇 `cli (x3)`。

![code_shape 2D 代码城市](docs/assets/city.png)

#### 3. 2D 多面体晶格（`polyhedron.png`）
六边形晶块为模块，虚线/实线多边形轮廓为业务域凸包与全局凸包。本仓库 5 组凸包边界清晰、晶格饱满度达 `90%`，说明模块聚类紧凑、跨层边界干净。

![code_shape 2D 多面体晶格](docs/assets/polyhedron.png)

---

## 安装

需要 Rust 工具链（Edition 2021）：

```bash
cargo install --path .
```

安装完成后验证：

```bash
code-shape --version
```

---

## 常用命令

### 1. 单次结构体检（`analyze`）

```bash
# 终端输出可读文本摘要
code-shape analyze .

# 输出精简 JSON（适合脚本解析或供 AI 读取）
code-shape analyze . --json

# 输出 Markdown 报告，同时落盘 report.json / report.md 与 SVG + PNG 图件
code-shape analyze . --format markdown --out-dir .code-shape --image-format both

# 指定仅扫描 C++ 并排除第三方库或生成代码
code-shape analyze /path/to/cpp_repo --lang cpp -e third_party -e '*.pb.cc'
```

### 2. 按需渲染 2D 图（`render`）

```bash
# 仅渲染代码城市，按测试覆盖染色，使用浅色蓝图主题并输出 2x 高清 PNG
code-shape render . \
  --mode city \
  --format png \
  --lens test \
  --theme blueprint-indigo \
  --scale 2 \
  --out-dir .code-shape
```

常用渲染参数：
- `--mode`：`all`（默认） | `tower` | `city` | `polyhedron`
- `--lens`：`volume`（体量，默认） | `coupling`（耦合） | `complexity`（复杂度） | `test`（测试）
- `--theme`：`slate-cyan`（默认深色） | `blueprint-indigo`（浅色蓝图） | `carbon-rust`（炭黑暖橙）
- `--no-fold`：展开同目录健康薄接口；`--no-edges`：隐藏依赖连线

### 3. 改动前后防劣化对比（`compare`）

推荐在较大功能开发或重构时使用 **Before → Edit → Compare** 工作流：

```bash
# 1. 改动前采集基线（建议写入仓库外目录，避免污染 git 工作区）
code-shape analyze . --out-dir /tmp/code-shape-before --image-format none

# 2. 执行代码修改与单元测试 ...

# 3. 改动后对比基线，并在架构劣化时返回退出码 2
code-shape compare /tmp/code-shape-before/report.json . \
  --json \
  --out-dir /tmp/code-shape-after \
  --image-format png \
  --fail-on-degraded
```

也支持直接对比两个仓库目录或两份历史 `report.json`：

```bash
code-shape compare /path/to/worktree-base /path/to/worktree-feat --format markdown
```

退出码约定：
- `0`：结构改善（`improved`）或稳定（`stable`）
- `2`：触发结构劣化（`degraded`，仅在传入 `--fail-on-degraded` 时返回）
- `1`：路径无效、未发现受支持的 Rust/C++ 源文件或输入 JSON 解析失败

---

## 劣化判定规则

`compare` 在触发以下**任意一项**时判定为 `degraded`：

1. 综合均衡得分下降 `>= 2.0` 分
2. 循环依赖环数净增
3. 跨域双向耦合对数净增
4. 异常胖接口数净增
5. 新增任意 `critical` 级别失衡诊断
6. 四个子维度（体量 / 耦合 / 复杂 / 测试）中任意一项骤降 `>= 5.0` 分
7. 失衡诊断总数净增且综合分下降超过 `0.5` 分

---

## AI Skill 集成

本仓库自带 AI Agent 技能文档 [skills/code-shape/SKILL.md](skills/code-shape/SKILL.md) 与完整 Schema 参考 [skills/code-shape/references/report_schema.md](skills/code-shape/references/report_schema.md)，可直接安装到支持 Skill 的 AI 编程助手中，用于在重构、PR 审查与功能开发前后自动执行结构防劣化检查。
