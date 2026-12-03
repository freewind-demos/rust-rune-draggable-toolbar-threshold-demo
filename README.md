# rust-rune-draggable-toolbar-threshold-demo

## 简介

一个可以自由拖动位置的悬浮图标工具条，用 rune 画在一个画布上。

它只验证一件事：**拖动阈值和点击容差是两回事**。

按下按钮时手指会抖一两像素。如果这种抖动被当成拖动，按钮就永远点不动；反过来，如果真的拖了十像素，抬手时也不能顺带把按钮切换一次。这个 demo 用一条自己写的 3pt 阈值把两种情况分开，并处理了框架自身点击容差与这条阈值之间的那条窄缝。

界面里没有说明文字：打开就是一个画布加一条浮在里面的工具条。点图标会切换选中态，按住图标拖动会移动整条工具条，指针停在图标上会出现带指向箭头的提示气泡。

## 快速开始

### 环境要求

- macOS 14 或更高（本 demo 只在这套环境验证过）。
- Rust 支持 edition 2024（rustc 1.85+）。
- 需要 GPU：rune 走 wgpu，无头出图也是真 GPU 渲染，不是软件画图。

### 运行

```bash
cargo run
```

编译首次要拉 rune 的全量依赖，本机实测约 1 分钟。并行编译多个 demo 时用 `cargo build -j 4`，别把机器打满。

无头出图（不弹窗，真 GPU 渲染）：

```bash
cargo run -- --snap /tmp/toolbar.png --scale 2 --size 960x640
```

两个预置场景：

```bash
# 选中第一个图标 + 第三个图标的气泡（气泡在工具条上方，箭头朝下）
cargo run -- --snap /tmp/tip.png --scale 2 --size 960x640 --scene tip

# 工具条贴到画布上边缘，上方放不下气泡，气泡翻到下面、箭头朝上
cargo run -- --snap /tmp/flip.png --scale 2 --size 960x640 --scene flip
```

想只截工具条那一块，加 `--crop toolbar`。

跑交互测试（无窗口，真跑布局与输入路由）：

```bash
cargo test
```

## 注意事项

**阈值 3pt 小于框架的 4pt 点击容差，中间那条缝必须自己堵。** rune 的 `CLICK_SLOP` 是 4pt：一次按下位移超过 4pt，框架就认为这不是点击，抬手时不会派发 `on_press`。本 demo 的阈值是 3pt，于是位移落在 3pt~4pt 之间时会出现「工具条已经动了，框架却仍然补一次 `on_press`」的状态。如果不处理，用户拖着工具条挪一点点，抬手会顺手切换按钮的选中态。解法是在拖动越过阈值时把 `press_moved` 置位，`on_press` 看到它就跳过切换。测试 `travel_between_the_3pt_threshold_and_the_4pt_click_slop_moves_without_clicking` 专门盯这个区间。

**键盘激活不能用 `press_moved` 拦。** 空格/回车和辅助功能激活一条 `on_press`，但没有按下点，天生不可能和拖动混淆。而 `press_moved` 可能是上一次鼠标拖动留下的（拖动抬手时框架根本不派发 `on_press`，没人清它）。所以判断条件是「有按下点 且 已越过阈值」，用 `Tx::press_point()` 区分。

**拖动只发给按下的那个元素，不冒泡。** 把 `on_drag` 挂在工具条上、按钮在工具条里，按下按钮时工具条收不到任何拖动事件。所以每个按钮都要挂同一套逻辑（本 demo 里是同一个 `toolbar_drag` 函数）；工具条自己再挂一次，只是为了内边距那圈几像素的缝隙也能拖。

**阈值判定要锁定。** 越过阈值后就把本次按下锁定成拖动，不再回退。否则「拖出去又拖回起点附近」会被重新判成没动过，抬手时误触发一次点击。

**位置用「起点 + 累计位移」算，不要逐帧累加 `d.dx`。** `Drag::dx/dy` 是从按下点算起的累计位移，直接 `起点 + 位移` 得到绝对位置；逐帧累加会在丢帧或钳制之后漂移。

**钳制靠同源常量。** 画布尺寸、工具条尺寸都是常量，`clamp_to_canvas` 直接用它们算边界，所以工具条永远拖不出画布，也不需要裁剪。

**图标不能用字符画。** 内置字体只有拉丁字形，`✎`、`★` 这类符号在没有 fallback 的环境里会渲染成豆腐块。这里全部用矩形、圆角、圆环和 45° 旋转的方块拼出来，无头渲染结果和窗口里完全一致。

**无头出图不是「只认状态」。** `--snap` 走的是真 GPU 管线，用它才能确认阴影、圆角、旋转箭头这些真的画出来了。检查尺寸可以用 `sips -g pixelWidth -g pixelHeight out.png`，`--scale 2` 下 960x640 应得到 1920x1280。

**不要长时间跑 GUI。** 交互路径全部由 `Runtime` 在测试里驱动，不需要真开窗口点。

## 教程

### 状态长什么样

```rust
struct State {
    pos: (f32, f32),              // 工具条左上角，画布坐标系
    selected: Option<usize>,      // 选中的按钮
    hover: Option<usize>,         // 指针停在哪个按钮上 → 决定气泡归属
    press_origin: Option<(f32, f32)>, // 本次按下的起点，None 表示没按着
    press_moved: bool,            // 本次按下是否已越过 3pt 阈值
}
```

`pos` 是绝对位置而不是位移，`press_origin` 是按下那一刻的 `pos`。这两者凑在一起，一次拖动就是一条直线：`pos = clamp(press_origin + (dx, dy))`。

### 一套拖拽逻辑，所有按钮共用

```rust
fn toolbar_drag(s: &mut State, d: &mut Drag) {
    match d.phase {
        Phase::Down => {
            s.press_origin = Some(s.pos);
            s.press_moved = false;
        }
        Phase::Move => {
            if !s.press_moved && d.dx.hypot(d.dy) > DRAG_THRESHOLD {
                s.press_moved = true;
            }
            if s.press_moved {
                if let Some(origin) = s.press_origin {
                    s.pos = clamp_to_canvas((origin.0 + d.dx, origin.1 + d.dy));
                }
            }
        }
        Phase::Up => {
            s.press_origin = None; // press_moved 故意留着，给同一帧稍后的 on_press 看
        }
    }
}
```

`d.dx.hypot(d.dy) > 3.0` 就是全部判定。`hypot` 而不是 `dx.abs() + dy.abs()`，是因为要的是直线距离：斜着抖动 2px+2px 的人眼看来还是没动。

每个按钮这样挂：

```rust
.on_drag(move |s: &mut State, d: &mut Drag, _tx: &mut Tx| toolbar_drag(s, d))
.on_press_tx(move |s: &mut State, tx: &mut Tx| toolbar_press(s, index, tx))
```

`Phase::Up` 不清 `press_moved`，是因为框架在同一次抬手时先派发拖动的 `Up`、再派发 `on_press`（两者按顺序进同一帧的队列）。要挡住那次 `on_press`，标志必须活到它执行完。

### 点击判定

```rust
fn toolbar_press(s: &mut State, index: usize, tx: &mut Tx) {
    let by_pointer = tx.press_point().is_some();
    if !(by_pointer && s.press_moved) {
        s.selected = if s.selected == Some(index) { None } else { Some(index) };
    }
    s.press_moved = false;
}
```

`press_moved` 在这里清，而不是在拖动 `Up` 里清，是因为这次点击到底算不算，只有这里知道。清完之后，即使拖动抬手时没人清（框架不派发 `on_press`），下一次按下也会在 `Phase::Down` 里重置。

### 边界钳制

```rust
fn clamp_to_canvas(p: (f32, f32)) -> (f32, f32) {
    (p.0.clamp(0.0, CANVAS_W - BAR_W), p.1.clamp(0.0, CANVAS_H - BAR_H))
}
```

按左上角钳制，而不是按中心：工具条尺寸是常量，`CANVAS - BAR` 正好是它贴着右下角时的位置。没有这一步，工具条会被拖出画布；加上之后不需要 `clip` 也不会溢出。

### 带指向箭头的提示气泡

气泡是一条绝对定位的浅色圆角矩形（反转配色：浅底深字），箭头是一个 45° 旋转的小方块：

```rust
el().size(ARROW, ARROW).radius(1.0)
    .rotate(std::f32::consts::FRAC_PI_4)
    .fill(t.text)
    .absolute(bubble_left + arrow_cx - ARROW / 2.0, arrow_top - ARROW / 2.0);
```

方块中心压住气泡的那条边，露在外的半个角就是尾巴；先画箭头、后画气泡，气泡的实心填充盖掉方块落在里面的那一半，接缝看不出来。

「方向对齐」体现在两处：

1. 上下翻转：上方空间够就放上面、箭头在下边；`pos.y - gap - TIP_H < 4` 时翻到工具条下面、箭头在上边。
2. 横向补偿：气泡被画布边缘挤偏时，箭头在气泡内部单独偏移，仍然正对按钮中心：

```rust
let bubble_left = (button_cx - TIP_W / 2.0).clamp(TIP_EDGE, CANVAS_W - TIP_W - TIP_EDGE);
let arrow_cx = (button_cx - bubble_left).clamp(ARROW, TIP_W - ARROW);
```

气泡归属由 `on_hover_change` 写入 `hover`；按着的时候（`press_origin.is_some()`）不画气泡，免得拖动途中气泡跟着乱飞。

### 无窗口跑交互

`rune::Runtime` 不需要窗口就能驱动完整的输入路由，真跑布局和命中测试：

```rust
let mut rt = Runtime::new(State::default(), view, WINDOW, Env { system_dark: true, scale: 2.0 });
rt.frame(0.0);
let (x, y) = rt.find("tool-lines").unwrap();
rt.pointer_move(x, y);
rt.pointer_down(x, y);
rt.pointer_move(x + 1.0, y);   // 抖 1pt
rt.pointer_up(x + 1.0, y);
rt.frame(0.0);
assert_eq!(rt.state.selected, Some(2));  // 仍然是点击
assert_eq!(rt.state.pos, START);         // 工具条没动
```

把 `1.0` 换成 `10.0`，断言就反过来：`pos` 往前走 10pt，`selected` 不变。再试 `3.5` 那条缝，就是上面「注意事项」里说的关键区间。

`--scene` 与 `on_hover_change` 是两条独立的路：前者给无头出图直接摆状态，后者验证真实指针进入/离开。测试 `hovering_an_icon_shows_its_tooltip_and_leaving_hides_it` 走后一条，出图的 `--scene tip` / `--scene flip` 走前一条。
