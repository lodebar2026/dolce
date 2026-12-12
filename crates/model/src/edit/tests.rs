use super::*;

/// 改调号重读：认不得的临时记号（四分音升）保留原 alter，不写 NaN；没记号的照新调号
#[test]
fn reread_keeps_alter_of_unknown_accidental() {
    let note = |step: &str, alter: &str, acc: &str| {
        format!("<note><pitch><step>{step}</step>{alter}<octave>4</octave></pitch><duration>1</duration><type>quarter</type>{acc}</note>")
    };
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><key><fifths>0</fifths></key>\
         <time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}</measure></part></score-partwise>",
        note("C", "<alter>0.5</alter>", "<accidental>quarter-sharp</accidental>"),
        note("F", "", "")
    );
    let mut doc = crate::fromxml::load_score_doc(&xml).expect("读得进").doc;
    let alters = |doc: &ScoreDoc| -> Vec<f64> {
        doc.songs[0].parts[0].measures[0]
            .elements
            .iter()
            .filter_map(|e| e.as_chord())
            .flat_map(|c| c.notes.iter().filter_map(|n| n.pitch.as_ref().map(|p| p.alter)))
            .collect()
    };
    assert_eq!(alters(&doc), vec![0.5, 0.0]);
    reread_key_at(&mut doc, 0, 0, 2.0, &mut NoHooks);
    assert_eq!(alters(&doc), vec![0.5, 1.0]);
}
