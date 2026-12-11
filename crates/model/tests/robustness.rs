//! 坏输入不 panic（wasm 里 panic 会弄坏整个实例）：审计时变异 fuzz 打出来的最小样例。

use dolce_model::formats::abc::emit::emit_123;
use dolce_model::fromxml::load_score_doc;

fn xml(notes: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name/></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
{notes}</measure></part></score-partwise>"#
    )
}

const C4: &str = "<pitch><step>C</step><octave>4</octave></pitch>";

/// 缺 `<duration>` / `<type>` 的音：原先 `jianpu_shape(0)` 折出无穷条减时线，`vec![..; usize::MAX]` panic
#[test]
fn xml_note_without_duration() {
    let src = xml(&format!("<note>{C4}</note><note>{C4}<duration>1</duration><type>quarter</type></note>"));
    let doc = load_score_doc(&src).expect("读得进").doc;
    emit_123(&doc);
}

/// 天文时值：不能折出上亿条增时线 / 上亿个 0
#[test]
fn xml_huge_duration() {
    let src = xml(&format!(
        "<note>{C4}<duration>1000000000</duration></note><note><rest/><duration>1000000000</duration></note>"
    ));
    let doc = load_score_doc(&src).expect("读得进").doc;
    emit_123(&doc);
}
