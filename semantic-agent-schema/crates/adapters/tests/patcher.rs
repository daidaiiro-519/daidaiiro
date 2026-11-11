//! JsonPatcher の試験。RFC 6902 の付録 A の例と、適用できない差分と、変更の 1 件の位置と前後の値を確かめる。
//! 検査の関数は、問題の一覧を返す。入力と期待値は、試験の中に書く。

use semantic_agent_schema_adapters::outbound::patcher::JsonPatcher;
use semantic_agent_schema_application::ports::{Patched, Patcher};
use semantic_agent_schema_domain::{Change, ChangeOp, ErrorCode, Failure};
use serde_json::Value;

fn apply(document: &str, patch: &str) -> Result<Patched, Failure> {
    JsonPatcher.apply(document.as_bytes(), patch)
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// (名前, 文書, 差分, 当てたあとの文書) の表から、当てた結果が期待と違うものの名前を返す。
fn result_mismatches(cases: &[(&str, &str, &str, &str)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(
            |(name, document, patch, expected)| match apply(document, patch) {
                Ok(patched) => {
                    let actual: Value = serde_json::from_slice(&patched.content).unwrap();
                    (actual != parse(expected)).then(|| format!("{name}: 結果が違う {actual}"))
                }
                Err(failure) => Some(format!("{name}: 失敗した {failure}")),
            },
        )
        .collect()
}

/// (名前, 文書, 差分) の表から、`code` で失敗しなかったものの名前を返す。
fn not_failed_with(code: ErrorCode, cases: &[(&str, &str, &str)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(name, document, patch)| match apply(document, patch) {
            Ok(_) => Some(format!("{name}: 成功してしまった")),
            Err(failure) if failure.code() == code => None,
            Err(failure) => Some(format!("{name}: code が違う {}", failure.code())),
        })
        .collect()
}

/// 変更の 1 件を `種類 位置 前=… 後=…` の文字列にする。
fn describe(change: &Change) -> String {
    let op = match change.op() {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    };
    format!(
        "{op} {} 前={} 後={}",
        change.instance_location(),
        change.before().unwrap_or("-"),
        change.after().unwrap_or("-")
    )
}

fn changes_of(document: &str, patch: &str) -> Vec<String> {
    apply(document, patch)
        .unwrap()
        .changes
        .iter()
        .map(describe)
        .collect()
}

#[test]
fn rfc6902_付録_a_の例が通る() {
    let problems = result_mismatches(&[
        (
            "A.1 オブジェクトのメンバーを足す",
            r#"{"foo":"bar"}"#,
            r#"[{"op":"add","reason":"r","path":"/baz","value":"qux"}]"#,
            r#"{"baz":"qux","foo":"bar"}"#,
        ),
        (
            "A.2 配列の要素を足す",
            r#"{"foo":["bar","baz"]}"#,
            r#"[{"op":"add","reason":"r","path":"/foo/1","value":"qux"}]"#,
            r#"{"foo":["bar","qux","baz"]}"#,
        ),
        (
            "A.3 オブジェクトのメンバーを取り除く",
            r#"{"baz":"qux","foo":"bar"}"#,
            r#"[{"op":"remove","reason":"r","path":"/baz"}]"#,
            r#"{"foo":"bar"}"#,
        ),
        (
            "A.4 配列の要素を取り除く",
            r#"{"foo":["bar","qux","baz"]}"#,
            r#"[{"op":"remove","reason":"r","path":"/foo/1"}]"#,
            r#"{"foo":["bar","baz"]}"#,
        ),
        (
            "A.5 値を置き換える",
            r#"{"baz":"qux","foo":"bar"}"#,
            r#"[{"op":"replace","reason":"r","path":"/baz","value":"boo"}]"#,
            r#"{"baz":"boo","foo":"bar"}"#,
        ),
        (
            "A.6 値を移す",
            r#"{"foo":{"bar":"baz","waldo":"fred"},"qux":{"corge":"grault"}}"#,
            r#"[{"op":"move","reason":"r","from":"/foo/waldo","path":"/qux/thud"}]"#,
            r#"{"foo":{"bar":"baz"},"qux":{"corge":"grault","thud":"fred"}}"#,
        ),
        (
            "A.7 配列の要素を移す",
            r#"{"foo":["all","grass","cows","eat"]}"#,
            r#"[{"op":"move","reason":"r","from":"/foo/1","path":"/foo/3"}]"#,
            r#"{"foo":["all","cows","eat","grass"]}"#,
        ),
        (
            "A.8 test が成功する",
            r#"{"baz":"qux","foo":["a",2,"c"]}"#,
            r#"[{"op":"test","path":"/baz","value":"qux"},{"op":"test","path":"/foo/1","value":2}]"#,
            r#"{"baz":"qux","foo":["a",2,"c"]}"#,
        ),
        (
            "A.10 入れ子のオブジェクトを足す",
            r#"{"foo":"bar"}"#,
            r#"[{"op":"add","reason":"r","path":"/child","value":{"grandchild":{}}}]"#,
            r#"{"foo":"bar","child":{"grandchild":{}}}"#,
        ),
        (
            "A.11 知らないメンバーは無視する",
            r#"{"foo":"bar"}"#,
            r#"[{"op":"add","reason":"r","path":"/baz","value":"qux","xyz":123}]"#,
            r#"{"foo":"bar","baz":"qux"}"#,
        ),
        (
            "A.14 ~ のエスケープの順",
            r#"{"/":9,"~1":10}"#,
            r#"[{"op":"test","path":"/~01","value":10}]"#,
            r#"{"/":9,"~1":10}"#,
        ),
        (
            "A.16 配列の値を末尾に足す",
            r#"{"foo":["bar"]}"#,
            r#"[{"op":"add","reason":"r","path":"/foo/-","value":["abc","def"]}]"#,
            r#"{"foo":["bar",["abc","def"]]}"#,
        ),
        (
            "4.5 copy",
            r#"{"a":{"b":{"c":"x"}}}"#,
            r#"[{"op":"copy","reason":"r","from":"/a/b/c","path":"/a/b/e"}]"#,
            r#"{"a":{"b":{"c":"x","e":"x"}}}"#,
        ),
        (
            "4.1 在るメンバーへの add は置き換え",
            r#"{"a":1}"#,
            r#"[{"op":"add","reason":"r","path":"/a","value":2}]"#,
            r#"{"a":2}"#,
        ),
        (
            "4.1 根への add は文書全体の置き換え",
            r#"{"a":1}"#,
            r#"[{"op":"add","reason":"r","path":"","value":[1]}]"#,
            r#"[1]"#,
        ),
        (
            "4.6 数は数値として等しければ test が通る",
            r#"{"a":1}"#,
            r#"[{"op":"test","path":"/a","value":1.0}]"#,
            r#"{"a":1}"#,
        ),
        (
            "4.6 オブジェクトはメンバーの並びに依らず等しい",
            r#"{"a":{"x":1,"y":2}}"#,
            r#"[{"op":"test","path":"/a","value":{"y":2,"x":1}}]"#,
            r#"{"a":{"x":1,"y":2}}"#,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 適用できない差分は_patch_not_applicable() {
    let problems = not_failed_with(
        ErrorCode::PatchNotApplicable,
        &[
            (
                "A.9 test が合わない",
                r#"{"baz":"qux"}"#,
                r#"[{"op":"test","path":"/baz","value":"bar"}]"#,
            ),
            (
                "A.12 親が無い位置への add",
                r#"{"foo":"bar"}"#,
                r#"[{"op":"add","reason":"r","path":"/baz/bat","value":"qux"}]"#,
            ),
            (
                "A.15 文字列と数は等しくない",
                r#"{"/":9,"~1":10}"#,
                r#"[{"op":"test","path":"/~01","value":"10"}]"#,
            ),
            (
                "存在しない位置の remove",
                r#"{"a":1}"#,
                r#"[{"op":"remove","reason":"r","path":"/nothing"}]"#,
            ),
            (
                "存在しない位置の replace",
                r#"{"a":1}"#,
                r#"[{"op":"replace","reason":"r","path":"/nothing","value":1}]"#,
            ),
            (
                "存在しない位置の test",
                r#"{"a":1}"#,
                r#"[{"op":"test","path":"/nothing","value":1}]"#,
            ),
            (
                "存在しない from の move",
                r#"{"a":1}"#,
                r#"[{"op":"move","reason":"r","from":"/nothing","path":"/b"}]"#,
            ),
            (
                "存在しない from の copy",
                r#"{"a":1}"#,
                r#"[{"op":"copy","reason":"r","from":"/nothing","path":"/b"}]"#,
            ),
            (
                "子への move",
                r#"{"a":{"b":1}}"#,
                r#"[{"op":"move","reason":"r","from":"/a","path":"/a/c"}]"#,
            ),
            (
                "要素数を超える添字への add",
                r#"{"a":[1]}"#,
                r#"[{"op":"add","reason":"r","path":"/a/2","value":0}]"#,
            ),
            (
                "先頭が 0 の添字",
                r#"{"a":[1,2]}"#,
                r#"[{"op":"replace","reason":"r","path":"/a/01","value":0}]"#,
            ),
            (
                "配列の - への replace",
                r#"{"a":[1]}"#,
                r#"[{"op":"replace","reason":"r","path":"/a/-","value":0}]"#,
            ),
            (
                "根の remove",
                r#"{"a":1}"#,
                r#"[{"op":"remove","reason":"r","path":""}]"#,
            ),
            (
                "value の無い add",
                r#"{"a":1}"#,
                r#"[{"op":"add","reason":"r","path":"/b"}]"#,
            ),
            (
                "知らない op",
                r#"{"a":1}"#,
                r#"[{"op":"merge","path":"/b","value":1}]"#,
            ),
            (
                "配列でない差分",
                r#"{"a":1}"#,
                r#"{"op":"remove","reason":"r","path":"/a"}"#,
            ),
            (
                "あとの操作の失敗",
                r#"{"a":1}"#,
                r#"[{"op":"replace","reason":"r","path":"/a","value":2},{"op":"remove","reason":"r","path":"/nothing"}]"#,
            ),
        ],
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 差分が_json_として読めなければ_invalid_json() {
    let problems = not_failed_with(
        ErrorCode::InvalidJson,
        &[(
            "閉じていない",
            r#"{"a":1}"#,
            r#"[{"op":"remove","reason":"r""#,
        )],
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn path_が_json_pointer_の形でなければ_pointer_malformed() {
    let problems = not_failed_with(
        ErrorCode::PointerMalformed,
        &[(
            "先頭が / でない",
            r#"{"a":1}"#,
            r#"[{"op":"remove","reason":"r","path":"a"}]"#,
        )],
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 失敗した差分は_当てられなかった位置を_instance_location_に持つ() {
    let failure = apply(
        r#"{"a":1}"#,
        r#"[{"op":"remove","reason":"r","path":"/nothing"}]"#,
    )
    .unwrap_err();
    assert_eq!(
        failure
            .instance_location()
            .map(|location| location.as_str()),
        Some("/nothing")
    );
}

#[test]
fn 変更の1件は_種類_位置_前後の値を持つ() {
    let problems = [
        (
            "新しいメンバーは add",
            changes_of(r#"{"a":1}"#, r#"[{"op":"add","reason":"r","path":"/b","value":"x"}]"#),
            vec![r#"add /b 前=- 後="x""#],
        ),
        (
            "在るメンバーへの add は replace",
            changes_of(r#"{"a":1}"#, r#"[{"op":"add","reason":"r","path":"/a","value":2}]"#),
            vec!["replace /a 前=1 後=2"],
        ),
        (
            "remove は前だけ",
            changes_of(r#"{"a":{"b":[1]}}"#, r#"[{"op":"remove","reason":"r","path":"/a"}]"#),
            vec![r#"remove /a 前={"b":[1]} 後=-"#],
        ),
        (
            "replace は前後",
            changes_of(
                r#"{"title":"定例会議"}"#,
                r#"[{"op":"replace","reason":"r","path":"/title","value":"週次会議"}]"#,
            ),
            vec![r#"replace /title 前="定例会議" 後="週次会議""#],
        ),
        (
            "配列の - は、足した添字の位置になる",
            changes_of(
                r#"{"a":[1,2]}"#,
                r#"[{"op":"add","reason":"r","path":"/a/-","value":3}]"#,
            ),
            vec!["add /a/2 前=- 後=3"],
        ),
        (
            "move は remove と add の 2 件",
            changes_of(r#"{"a":1}"#, r#"[{"op":"move","reason":"r","from":"/a","path":"/b"}]"#),
            vec!["remove /a 前=1 後=-", "add /b 前=- 後=1"],
        ),
        (
            "copy は add の 1 件",
            changes_of(r#"{"a":1}"#, r#"[{"op":"copy","reason":"r","from":"/a","path":"/b"}]"#),
            vec!["add /b 前=- 後=1"],
        ),
        (
            "test は変更を作らない",
            changes_of(r#"{"a":1}"#, r#"[{"op":"test","path":"/a","value":1}]"#),
            vec![],
        ),
        (
            "位置の ~ と / はエスケープして持つ",
            changes_of(
                r#"{"a/b":1}"#,
                r#"[{"op":"replace","reason":"r","path":"/a~1b","value":2}]"#,
            ),
            vec!["replace /a~1b 前=1 後=2"],
        ),
        (
            "操作の順に並ぶ",
            changes_of(
                r#"{"a":1,"b":2}"#,
                r#"[{"op":"replace","reason":"r","path":"/b","value":3},{"op":"remove","reason":"r","path":"/a"}]"#,
            ),
            vec!["replace /b 前=2 後=3", "remove /a 前=1 後=-"],
        ),
    ]
    .into_iter()
    .filter(|(_, actual, expected)| actual != expected)
    .map(|(name, actual, _)| format!("{name}: {actual:?}"))
    .collect::<Vec<_>>();
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 当てた内容は_字下げ2文字と末尾の改行で返る() {
    let patched = apply(
        r#"{"$schema":"urn:x","title":"a"}"#,
        r#"[{"op":"replace","reason":"r","path":"/title","value":"b"}]"#,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(patched.content).unwrap(),
        "{\n  \"$schema\": \"urn:x\",\n  \"title\": \"b\"\n}\n"
    );
}

// ---- 理由 ----

/// 変更の 1 件ごとの理由。
fn reasons_of(document: &str, patch: &str) -> Vec<String> {
    apply(document, patch)
        .unwrap()
        .changes
        .iter()
        .map(|change| change.reason().as_str().to_owned())
        .collect()
}

#[test]
fn 変更の理由は_その差分の操作の理由になる() {
    let reasons = reasons_of(
        r#"{"a":1,"b":2}"#,
        r#"[
            {"op":"replace","path":"/a","value":3,"reason":"a を直す"},
            {"op":"remove","path":"/b","reason":"b は要らない"},
            {"op":"add","path":"/c","value":4,"reason":"c を足す"}
        ]"#,
    );
    assert_eq!(reasons, ["a を直す", "b は要らない", "c を足す"]);
}

#[test]
fn move_は_取り除きと足しの2件になり_どちらにも同じ理由が付く() {
    let reasons = reasons_of(
        r#"{"a":1}"#,
        r#"[{"op":"move","from":"/a","path":"/b","reason":"名前を変える"}]"#,
    );
    assert_eq!(reasons, ["名前を変える", "名前を変える"]);
}

#[test]
fn copy_は_足しの1件になり_操作の理由が付く() {
    let reasons = reasons_of(
        r#"{"a":1}"#,
        r#"[{"op":"copy","from":"/a","path":"/b","reason":"写す"}]"#,
    );
    assert_eq!(reasons, ["写す"]);
}

#[test]
fn test_は値を変えないので_理由が無くても通る() {
    let patched = apply(
        r#"{"a":1}"#,
        r#"[{"op":"test","path":"/a","value":1},{"op":"replace","path":"/a","value":2,"reason":"直す"}]"#,
    )
    .unwrap();
    assert_eq!(patched.changes.len(), 1);
}

#[test]
fn 値を変える操作に理由が無ければ_patch_not_applicable() {
    let problems = not_failed_with(
        ErrorCode::PatchNotApplicable,
        &[
            (
                "add",
                r#"{"a":1}"#,
                r#"[{"op":"add","path":"/b","value":1}]"#,
            ),
            ("remove", r#"{"a":1}"#, r#"[{"op":"remove","path":"/a"}]"#),
            (
                "replace",
                r#"{"a":1}"#,
                r#"[{"op":"replace","path":"/a","value":2}]"#,
            ),
            (
                "move",
                r#"{"a":1}"#,
                r#"[{"op":"move","from":"/a","path":"/b"}]"#,
            ),
            (
                "copy",
                r#"{"a":1}"#,
                r#"[{"op":"copy","from":"/a","path":"/b"}]"#,
            ),
        ],
    );
    assert_eq!(problems, Vec::<String>::new());
}
