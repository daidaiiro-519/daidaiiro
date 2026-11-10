// SPDX-License-Identifier: MIT
//! シーケンス図 ── **参加者とメッセージの宣言から、class だけで書いた SVG を組む。**
//!
//! 図の大きさは「表示する欄の幅」（宣言の `width`）に従う。参加者は幅いっぱいに等間隔で並べ、
//! 縦はメッセージの数から計算する。**値は書かない** ── 色 ・ 線 ・ 文字の大きさは class が持ち、
//! ここが書くのは座標とテキストだけである。
//!
//! 出力は [`crate::publish::generated`] へ渡す（figure ・ chart と同じ解決と検査1〜4）。
//! 文字が区間に収まらないときは、検査4が検出する。

use serde_json::{Map, Value};

use crate::props::esc;
use crate::py::fixed;
use crate::style;
use crate::text;
use crate::theme::{self, PLAIN};

/// 参加者1人の配置。
struct Lane {
    id: String,
    label: String,
    shape: &'static str,
    title: &'static str,
    box_w: f64,
    x: f64,
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// 役割を、許す名前の中から選ぶ。**空は役割なし。知らない役割は断る。**
fn role_of<'a>(role: &str, allowed: &[&'a str]) -> Result<Option<&'a str>, String> {
    if role.is_empty() {
        return Ok(None);
    }
    allowed
        .iter()
        .find(|a| **a == role)
        .map(|a| Some(*a))
        .ok_or_else(|| {
            format!(
                "知らない role: {role}。使えるのは {} である",
                allowed.join("／")
            )
        })
}

fn num(v: f64) -> String {
    fixed(v, 1)
}

/// 宣言からシーケンス図を組む。
///
/// # Errors
///
/// 参加者が無い ・ id が重なる ・ メッセージが知らない参加者を指す ・ 幅が参加者の箱に足りない ・
/// トークンが無いときに返す。
#[allow(clippy::too_many_lines)]
pub fn render_sequence(d: &Value, theme_: Option<&Map<String, Value>>) -> Result<String, String> {
    let st = style::resolve(
        PLAIN,
        None,
        Some(theme_.unwrap_or_else(|| theme::default_theme())),
    )?;
    let pad = st.num("chart.pad")?;
    let gap = st.num("chart.gap")?;
    let head_h = st.num("chart.exchange-head-h")?;
    let row_h = st.num("chart.exchange-row-h")?;
    let box_h = st.num("chart.exchange-box-h")?;
    let rise = st.num("chart.exchange-self-rise")?;
    let drop = st.num("chart.exchange-self-drop")?;
    let fs = st.num("font.size")?;
    let fs_title = st.num("font.size-title")?;
    let fs_note = st.num("font.size-note")?;
    let base = st.num("font.baseline-ratio")?;
    let box_pad = st.num("size.box-pad-x")?;
    let box_min = st.num("size.box-min-w")?;

    let width = d
        .get("width")
        .map_or_else(
            || st.num("chart.sequence-width"),
            |w| {
                w.as_f64()
                    .filter(|w| *w > 0.0)
                    .ok_or_else(|| "width は正の数でなければならない".to_owned())
            },
        )?
        .round();
    let given = d
        .get("participants")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or("participants が要る ── [{\"id\": ..., \"label\": ...}]")?;
    let mut lanes: Vec<Lane> = Vec::new();
    for p in given {
        let id = str_of(p, "id");
        if id.is_empty() || lanes.iter().any(|l| l.id == id) {
            return Err(format!("participants の id が空か重なっている: {id:?}"));
        }
        let label = if p.get("label").is_some() {
            str_of(p, "label")
        } else {
            id.clone()
        };
        let role = role_of(&str_of(p, "role"), &["focus", "boundary"])?;
        let box_w = (text::width(&label, fs_title) + box_pad * 2.0).max(box_min);
        let (shape, title) = match role {
            Some("focus") => ("box focus", "title focus"),
            Some(_) => ("boundary", "title"),
            None => ("box", "title"),
        };
        lanes.push(Lane {
            id,
            label,
            shape,
            title,
            box_w,
            x: 0.0,
        });
    }
    // 参加者は、左右の余白（箱の半分と余白）の内側に等間隔に並べる。
    // 間隔は chart.sequence-max-gap までにし、余った幅は左右に等しく分けて中央に寄せる
    let n = lanes.len();
    let left = pad + lanes[0].box_w / 2.0;
    let right = width - pad - lanes[n - 1].box_w / 2.0;
    if n > 1 {
        if right <= left {
            return Err(format!("width {width} は参加者の箱が並ぶには狭い"));
        }
        let max_gap = st.num("chart.sequence-max-gap")?;
        let step = ((right - left) / (n - 1) as f64).min(max_gap);
        let offset = (right - left - step * (n - 1) as f64) / 2.0;
        for (i, l) in lanes.iter_mut().enumerate() {
            l.x = left + offset + step * i as f64;
        }
    } else {
        lanes[0].x = width / 2.0;
    }
    if lanes
        .windows(2)
        .any(|w| w[1].x - w[0].x < (w[0].box_w + w[1].box_w) / 2.0)
    {
        return Err(format!("width {width} は参加者の箱が重なるほど狭い"));
    }

    let messages = d
        .get("messages")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let top = pad + head_h;
    let lanes_end = top + row_h * messages.len() as f64;
    let note = str_of(d, "note");
    let height = if note.is_empty() {
        lanes_end + pad
    } else {
        lanes_end + pad + fs_note + pad
    };

    let mut body: Vec<String> = Vec::new();
    for l in &lanes {
        body.push(format!(
            "<line class=\"grid\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
            num(l.x),
            num(pad + box_h),
            num(l.x),
            num(lanes_end)
        ));
    }
    for l in &lanes {
        body.push(format!(
            "<rect class=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
            l.shape,
            num(l.x - l.box_w / 2.0),
            num(pad),
            num(l.box_w),
            num(box_h)
        ));
        body.push(format!(
            "<text class=\"{}\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            l.title,
            num(l.x),
            num(pad + box_h / 2.0 + fs_title * base),
            esc(&l.label)
        ));
    }

    let index = |id: &str| -> Result<usize, String> {
        lanes
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| format!("messages が知らない参加者を指している: {id:?}"))
    };
    for (r, m) in messages.iter().enumerate() {
        let (a, b) = (index(&str_of(m, "from"))?, index(&str_of(m, "to"))?);
        let role = role_of(&str_of(m, "role"), &["focus", "warn"])?;
        let label = str_of(m, "label");
        let y = top + row_h * (r as f64 + 0.5);
        let (line, text_class) = match role {
            Some(role) => (format!("flow {role}"), format!("label {role}")),
            None => ("flow".to_owned(), "label".to_owned()),
        };
        if a == b {
            // 自分への矢印 ── 右へ折り返し、ラベルは右に置く。右端の参加者は左へ折り返す
            let x = lanes[a].x;
            let leftward = a == n - 1 && n > 1;
            let out = if leftward {
                x - gap * 2.0
            } else {
                x + gap * 2.0
            };
            body.push(format!(
                "<path class=\"{line}\" d=\"M{},{} H{} V{} H{}\"/>",
                num(x),
                num(y - row_h * rise),
                num(out),
                num(y + row_h * drop),
                num(x)
            ));
            if !label.is_empty() {
                let (lx, anchor) = if leftward {
                    (out - gap / 2.0, "end")
                } else {
                    (out + gap / 2.0, "start")
                };
                body.push(format!(
                    "<text class=\"{text_class}\" x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\">{}</text>",
                    num(lx),
                    num(y + fs * base),
                    esc(&label)
                ));
            }
            continue;
        }
        body.push(format!(
            "<path class=\"{line}\" d=\"M{},{} L{},{}\"/>",
            num(lanes[a].x),
            num(y),
            num(lanes[b].x),
            num(y)
        ));
        if !label.is_empty() {
            // ラベルは、途中のライフラインで区切られた区間のうち一番広い区間の真ん中に置く
            let (lo, hi) = (a.min(b), a.max(b));
            let mut best = (lo, lanes[lo + 1].x - lanes[lo].x);
            for i in lo..hi {
                let w = lanes[i + 1].x - lanes[i].x;
                if w > best.1 {
                    best = (i, w);
                }
            }
            let mx = (lanes[best.0].x + lanes[best.0 + 1].x) / 2.0;
            body.push(format!(
                "<text class=\"{text_class}\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
                num(mx),
                num(y - gap / 2.0),
                esc(&label)
            ));
        }
    }
    if !note.is_empty() {
        body.push(format!(
            "<text class=\"note\" x=\"{}\" y=\"{}\" text-anchor=\"start\">{}</text>",
            num(pad),
            num(lanes_end + pad + fs_note),
            esc(&note)
        ));
    }
    Ok(format!(
        "<svg class=\"wf-fig\" viewBox=\"0 0 {} {}\" width=\"100%\" style=\"max-width:{}px\" role=\"img\">{}</svg>",
        fixed(width, 0),
        fixed(height.ceil(), 0),
        fixed(width, 0),
        body.concat()
    ))
}
