"""docs の元データ（progress.json ・ essence/essence.json ・ abstract-modeling ・ concrete-modeling の JSON）から、進み具合のページ index.html を描画する。"""
import html
import json
from pathlib import Path

D = Path(__file__).resolve().parent
h = html.escape
progress = json.loads((D / "progress.json").read_text())
essence = json.loads((D / "essence" / "essence.json").read_text())
figure = (D / "essence" / "figs" / "dependencies.svg").read_text()

LABEL = {"done": "済み", "review": "確認待ち", "doing": "進行中", "todo": "まだ"}
PLACE = {"essence": "本質", "abstract": "抽象モデリング", "concrete": "具体モデリング"}

STYLE = """<style>
:root{--bg:#f5f7f4;--card:#fff;--fg:#1b201e;--soft:#5d6763;--line:#d7ddd8;--accent:#1d6b57;--accent-bg:#e2f1ec;--doing:#8a5a00;--doing-bg:#fdf1d6;--todo:#6b7470;--todo-bg:#eef0ee}
@media (prefers-color-scheme:dark){:root:not([data-theme="light"]){--bg:#141816;--card:#1c2220;--fg:#e4e9e6;--soft:#a3ada8;--line:#343c39;--accent:#79c7b0;--accent-bg:#1b2f29;--doing:#f0c56a;--doing-bg:#3a2f15;--todo:#a3ada8;--todo-bg:#242b29;color-scheme:dark}}
:root[data-theme="dark"]{--bg:#141816;--card:#1c2220;--fg:#e4e9e6;--soft:#a3ada8;--line:#343c39;--accent:#79c7b0;--accent-bg:#1b2f29;--doing:#f0c56a;--doing-bg:#3a2f15;--todo:#a3ada8;--todo-bg:#242b29;color-scheme:dark}
body{background:var(--bg);color:var(--fg);font:15px/1.75 "Noto Sans JP",system-ui,sans-serif;margin:0;padding-inline:16px;padding-block:24px 56px}
main{max-width:1080px;margin:0 auto;display:grid;gap:22px}
h1{font-size:1.5rem;margin:0;text-wrap:balance}h2{font-size:1.1rem;margin:0}h3{font-size:.95rem;margin:4px 0 0}p{margin:0}.soft{color:var(--soft)}
.steps{display:grid;grid-template-columns:repeat(8,minmax(0,1fr));gap:8px}
@media (max-width:860px){.steps{grid-template-columns:repeat(2,minmax(0,1fr))}}
.step{display:grid;gap:4px;align-content:start;padding:10px;border-radius:10px;border:1px solid var(--line);background:var(--card);color:inherit;text-decoration:none;min-width:0}
.step .n{font-size:.75rem;color:var(--soft)}.step b{font-size:.9rem;line-height:1.4}
.tag{justify-self:start;font-size:.72rem;font-weight:700;padding:0 8px;border-radius:999px}
.done{background:var(--accent-bg);color:var(--accent)}.review{background:var(--doing-bg);color:var(--doing)}.doing{background:var(--doing-bg);color:var(--doing)}.todo{background:var(--todo-bg);color:var(--todo)}
.step.is-doing,.step.is-review{border:2px solid var(--doing)}.step.is-done{border-color:var(--accent)}
section{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:16px;display:grid;gap:10px;min-width:0}
section.is-doing,section.is-review{border:2px solid var(--doing)}section.is-todo{opacity:.75}
table{border-collapse:collapse;width:100%;font-size:.9rem}th,td{border-bottom:1px solid var(--line);padding:6px 8px;text-align:left;vertical-align:top}th{color:var(--soft);font-size:.8rem}
.tw{overflow-x:auto}.fig{background:#fff;border:1px solid var(--line);border-radius:8px;padding:10px;max-width:640px;overflow-x:auto}.fig svg{width:100%;height:auto}
.ba{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}@media (max-width:640px){.ba{grid-template-columns:minmax(0,1fr)}}.ba>div{border:1px solid var(--line);border-radius:8px;padding:10px;display:grid;gap:4px;min-width:0}.head{display:flex;flex-wrap:wrap;gap:8px;align-items:center}
</style>"""


def table(head, rows):
    th = "".join(f"<th>{h(x)}</th>" for x in head)
    body = "".join("<tr>" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for r in rows)
    return f'<div class="tw"><table><thead><tr>{th}</tr></thead><tbody>{body}</tbody></table></div>'


def step1():
    deps = [[h(d["from"]), h(d["to"]), ("よい" if d["allowed"] else "不可") + (f"（{h(d['when'])}）" if d.get("when") else ""), " ・ ".join(d["basis"])] for d in essence["dependencies"]]
    decs = [[d["id"], h(d["text"]), " ・ ".join(d["basis"])] for d in essence["decisions"]]
    words = [[w["id"], "<br>".join(h(l) for l in w["lines"]), h(w["about"])] for w in essence["words"]]
    opens = [[o["id"], h(o["text"])] for o in essence["open"]]
    return (
        f'<h3>依存の向き</h3><div class="fig">{figure}</div>'
        + table(["から", "へ", "依存", "根拠"], deps)
        + "<h3>決まったこと</h3>" + table(["id", "決まったこと", "根拠"], decs)
        + "<details><summary>利用者の言葉</summary>" + table(["id", "言葉（そのまま）", "何について"], words) + "</details>"
        + "<h3>まだ決めていないこと</h3>" + table(["id", "中身"], opens)
        + "<h3>Creator の外で決めること</h3>" + table(["id", "中身"], [[o["id"], h(o["text"])] for o in essence.get("outside", [])])
    )


def step2(m):
    fig = (D / m["figure"]).read_text()
    ctx = [[h(c["name"]), h(c["kind"]), h(c["does"]), h(c["why"])] for c in m["contexts"]]
    same = [[h(w["word"]), h(w["Skill"]), h(w["Agent"])] for w in m["same_word"]]
    rel = [[h(r["from"]) + " → " + h(r["to"]), h(r["type"]), h(r["note"])] for r in m["relations"]]
    terms = [[h(t["term"]) + ("（提案）" if t.get("proposal") else ""), h(t["means"]), h(t["not"])] for t in m["terms"]]
    dec = [[h(d["point"]), h(d["choice"]), h(d["why"]), h(d["other"])] for d in m["decided"]]
    scenes = "".join(
        f'<h3>{h(sc["name"])}</h3><div class="ba"><div><b>区切りが無いと</b><p>{h(sc["before"])}</p></div><div><b>区切ると</b><p>{h(sc["after"])}</p></div></div><p class="soft">{h(sc["why"])}</p>'
        for sc in m["scenes"]
    )
    fx = m["essence_fix"]
    return (
        f'<p class="soft">切り方：{h(m["rule"])}</p>'
        + f'<h3>区切られた文脈の地図</h3><div class="fig">{fig}</div>'
        + table(["文脈", "区分", "中のモデルと言葉", "ここでの意味"], ctx)
        + "<h3>同じ語が、文脈ごとに何を指すか</h3>" + table(["語", "Skill", "Agent"], same)
        + "<h3>文脈どうしの関係</h3>" + table(["関係", "型", "補足"], rel)
        + "<h3>この区切りで変わる場面</h3>" + scenes
        + "<h3>決めたことと、退けた案</h3>" + table(["論点", "採ったもの", "理由", "退けた案と、戻す条件"], dec)
        + "<details><summary>言葉（ユビキタス言語の候補）</summary>" + table(["語", "意味", "使わない使い方"], terms) + "</details>"
        + ("<h3>本質の直し（反映済み）</h3>" if fx.get("applied") else "<h3>本質の直し（提案）</h3>") + table(["id", "いま", "直したあと", "理由"], [[fx["id"], h(fx["before"]), h(fx["after"]), h(fx["why"])]])
        + "<h3>段3で書くユースケースの候補</h3>" + "".join(f"<p>・{h(o)}</p>" for o in m["usecases_next"])
        + "<h3>まだ決めていないこと</h3>" + "".join(f"<p>・{h(o)}</p>" for o in m["open"])
        + f'<p class="soft">通したもの：{h(" ／ ".join(m["reviewed_by"]))}</p>'
    )

def step3(m):
    fig = (D / "abstract-modeling" / "figs" / "u1.svg").read_text()
    ucs = [[h(u["id"]), h(u["level"]), h(u["name"]), h(u["context"]), h(u["note"])] for u in m["usecases"]]
    actors = [[h(a["who"]), h(a["what"])] for a in m["actors"]]
    u1 = m["u1"]
    steps = "".join(f"<li>{h(x)}</li>" for x in u1["steps"])
    ext = [[h(e["at"]), h(e["if"]), h(e["then"])] for e in u1["extensions"]]
    facts = [[h(f["what"]), h(f["fact"]), h(f["source"])] for f in m["facts"]]
    back = [[h(b["what"]), h(b["why"])] for b in m["back_to_step2"]]
    return (
        f'<p class="soft">設計スコープ：{h(m["scope"])}</p>'
        + "<h3>主アクターと利害関係者</h3>" + table(["誰", "関心"], actors)
        + "<h3>ユースケースの一覧</h3>" + table(["id", "目的レベル", "ユースケース", "区切られた文脈", "補足"], ucs)
        + f'<h3>U1 Skill を作る（振る舞い）</h3><div class="fig" style="max-width:520px">{fig}</div>'
        + table(["項目", "中身"], [["目的", h(u1["goal"])], ["引き金", h(u1["trigger"])], ["事前条件", h(u1["pre"])],
            ["成功時保証", "<br>".join(h(x) for x in u1["success"])], ["最低保証", "<br>".join(h(x) for x in u1["minimal"])]])
        + f"<p><b>主成功シナリオ</b></p><ol>{steps}</ol>"
        + "<p><b>拡張（条件を先に出し切る）</b></p>" + table(["どこで", "条件", "どうする"], ext)
        + "<h3>U3 Agent を作る（主成功シナリオ）</h3><ol>" + "".join(f"<li>{h(x)}</li>" for x in m["u3_bones"]) + "</ol>"
        + "<h3>原文で確かめた AI ツールの事実</h3>" + table(["何", "事実", "出どころ"], facts)
        + ("<h3>段2へ戻す直し（提案）</h3>" + table(["直すこと", "理由"], back) if back else "")
        + "<h3>決めてほしいこと</h3>" + table(["問い", "足すと", "足さないと（足す代わりに負うもの）"], [[h(d["q"]), h(d["pro"]), h(d["con"])] for d in m.get("decide", [])])
        + "<h3>まだ決めていないこと</h3>" + "".join(f"<p>・{h(o)}</p>" for o in m["open"])
        + f'<p class="soft">通したもの：{h(" ／ ".join(m["reviewed_by"]))}</p>'
    )


def body(step):
    if step["n"] == 1:
        return step1()
    data = D / ("abstract-modeling" if step["place"] == "abstract" else "concrete-modeling") / "model.json"
    if data.exists():
        part = json.loads(data.read_text()).get(f"step{step['n']}")
        if part and step["n"] == 2:
            return step2(part)
        if part and step["n"] == 3:
            return step3(part)
    return f'<p class="soft">完成イメージ：{h(step["deliverable"])}</p>'


cards = "".join(
    f'<a class="step is-{s["status"]}" href="#step{s["n"]}"><span class="n">段{s["n"]}</span><b>{h(s["name"])}</b><span class="tag {s["status"]}">{LABEL[s["status"]]}</span></a>'
    for s in progress["steps"]
)
sections = "".join(
    f'<section id="step{s["n"]}" class="is-{s["status"]}"><div class="head"><h2>段{s["n"]} {h(s["name"])}</h2><span class="tag {s["status"]}">{LABEL[s["status"]]}</span>'
    + (f'<span class="soft">コミット {h(s["commit"])}</span>' if s.get("commit") else "")
    + f'</div><p class="soft">問い：{h(s["question"])} ／ 置く所：{PLACE[s["place"]]}</p>'
    + "".join(f'<p><a href="{h(v["url"])}">{h(v["title"])}</a></p>' for v in s.get("views", []))
    + f'{body(s)}</section>'
    for s in progress["steps"]
)
page = f"""<title>{h(progress['title'])}</title>
{STYLE}
<main>
<header style="display:grid;gap:6px"><h1>{h(progress['title'])}</h1><p>{h(progress['summary'])}</p></header>
<nav class="steps" aria-label="段">{cards}</nav>
{sections}
</main>"""
(D / "index.html").write_text(page)
