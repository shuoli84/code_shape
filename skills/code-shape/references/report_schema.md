# `code-shape` 结构化报告 Schema 与劣化判定参考

## 1. `report.json` 核心字段（`schema_version: "2.0"`）

```json
{
  "schema_version": "2.0",
  "repo_name": "my_repo",
  "root_path": "/abs/path",
  "languages": ["cpp", "rust"],
  "crate_names": ["my_repo"],
  "summary": {
    "total_code_lines": 12000,
    "total_test_lines": 4500,
    "prod_file_count": 85,
    "folded_node_count": 52,
    "group_count": 8,
    "core_node_count": 40,
    "thin_endpoint_count": 38,
    "folded_cluster_count": 5,
    "fat_endpoint_count": 2,
    "max_depth_layer": 5,
    "cycle_count": 0,
    "mutual_group_pair_count": 0
  },
  "scores": {
    "overall": 78.4,
    "volume": 72.1,
    "coupling": 94.0,
    "complexity": 68.5,
    "test": 86.0,
    "volume_gini": 0.382,
    "group_volume_gini": 0.310
  },
  "shape_metrics": {
    "tower_eccentricity": 0.112,
    "tower_group_chords": 6,
    "city_districts": 8,
    "polyhedron_isotropy": 0.94,
    "polyhedron_group_hulls": 8
  },
  "findings": [
    {
      "kind": "fat_endpoint",
      "severity": "critical",
      "target_node_id": "my_repo::api::order",
      "file_path": "src/api/order.rs",
      "title": "异常膨胀接口：my_repo::api::order",
      "detail": "接口文件达 310 LOC..."
    }
  ],
  "cycles": [],
  "mutual_group_pairs": [],
  "groups": [],
  "nodes": []
}
```

## 2. 节点角色（`role`）

| `role` | 含义 | 是否计入核心重心与核心 Gini |
| :--- | :--- | :---: |
| `core` | 业务核心模块（非叶端或有内部复用） | 是 |
| `wiring` | `main.rs` / `lib.rs` / `mod.rs` / `main.cpp` 及纯转发伞头文件等装配入口 | 否（轻量） |
| `thin_endpoint` | 健康薄接口/子命令/Handler（单接口单文件，低复杂度） | 否（默认折叠为簇） |
| `endpoint_cluster` | 同目录多个 `thin_endpoint` 折叠后的轻量簇 | 否 |
| `fat_endpoint` | 塞入过重业务逻辑的超标接口文件（不折叠，直接告警） | 是（直接警示） |

## 3. 失衡诊断类型（`findings[].kind`）与修复建议

| `kind` | 含义 | 推荐重构方向 |
| :--- | :--- | :--- |
| `god_module` | 单个核心模块占据仓库过大体量比例 | 按职责拆分为高内聚子模块 |
| `fat_endpoint` | 入口/命令/接口文件体量或复杂度超标 | 下沉业务编排到 `application` / `domain`，入口仅保留参数校验与调用 |
| `dependency_cycle` | 强连通分量循环依赖（跨模块重罚，同 `mod` 兄弟小环轻警告） | 抽离共享领域模型或引入 Trait 反转依赖方向 |
| `mutual_group_coupling` | 两个顶层业务域/Crate 互相依赖 | 梳理单向依赖层次或提取公共底层模块 |
| `unstable_foundation` | 高扇入底层模块反而依赖大量外层模块 | 剥离底层对上层的反向引用 |
| `complexity_hotspot` | 单函数有效代码超长（>100 行，对齐 Clippy 默认值）或单函数/文件控制流分支过多 | 提取纯函数与阶段性辅助方法 |
| `unsafe_cluster` | 非安全底层操作过度集中（Rust `unsafe` 块/签名；C++ `reinterpret_cast`/`const_cast`/裸 `new`-`delete`/`malloc`-`free`/内联 `asm`） | 收敛到独立 FFI/底层安全封装边界，在 C++ 优先使用 RAII/智能指针并补充单测 |
| `untested_module` | 大体量模块或分组缺少测试覆盖（已自动归功 `tests/`、外置 `*_tests.rs` 及 C++ `*_test.cpp` 穿透关联的 `.hpp`/`.cpp`） | 为核心路径补充单元或集成测试 |

## 4. `compare` 劣化判定规则（`verdict`）

触发以下**任意一项**即判定为 `degraded`（`degraded: true`）：
1. 综合均衡分下降 `>= 2.0` 分（`deltas.overall <= -2.0`）。
2. 循环依赖环数净增（`deltas.cycles > 0`）。
3. 跨域双向耦合对数净增（`deltas.mutual_group_pairs > 0`）。
4. 异常胖接口数净增（`deltas.fat_endpoints > 0`）。
5. 新增任意 `critical` 级别失衡诊断。
6. 四维子分（体量 / 耦合 / 复杂 / 测试）中任意一项骤降 `>= 5.0` 分。
7. 失衡诊断数净增且综合分下降超过 `0.5` 分。

未触发劣化条件时：若综合分提升 `>= 1.5`、或消除了环/双向耦合/胖接口、或诊断总数净减少，则判定为 `improved`；否则判定为 `stable`。

## 5. 三张 2D 图的视觉判读速查

- **`tower.png`（2D 分层塔 / 同心扇区靶盘）**：内环为无内部依赖的底层（`Layer 0`），越向外层级越高；圆心靶点偏心率越接近 `0%` 越均衡；橙/红色弧块代表失衡警示。
- **`city.png`（2D 代码城市 / 嵌套矩形树图）**：街区面积 = 分组代码量，块面积 = 文件代码量，块顶部亮色横条 = 测试覆盖；一眼识别超大单块与无测试盲区。
- **`polyhedron.png`（2D 多面体晶格 / 力导向凸包）**：六边形晶块为模块，分组多边形轮廓为业务域凸包，外围虚线为全局凸包；晶簇越分离清晰、跨组连线越少、饱满度越接近 `100%`，架构边界越干净。
