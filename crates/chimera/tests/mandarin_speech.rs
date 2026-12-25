//! Mandarin speech (the Speak tab): each syllable's tone drawn as pitch, measured on the voice's
//! own output. The four tones on one syllable (mā má mǎ mà) must be four shapes: 1 high and level,
//! 2 rising, 3 low and dipping (rising again at a phrase's end), 4 falling from high.
use chimera::anatomy::human::BODY_MALE;
use chimera::phonetics::Segment;
use chimera::phonetics::english::{EnglishG2P, Phrase};
use chimera::phonetics::mandarin::{MandarinLexicon, tone_pitch};
use chimera::phonetics::speak::to_phrases;
use chimera::phonetics::syllables::Lang;
use chimera::phonetics::planner::{PhraseInput, PlanOptions, plan_phrases};
use chimera::voice::human_voice::{HumanVoice, SourcePatch, oversample_for};

const FS: f64 = 48000.0;
const BASE: f64 = 110.0;

fn phrases(text: &str) -> Vec<Phrase> {
    to_phrases(text, Lang::En, &EnglishG2P::new(), &chimera::phonetics::spanish::SpanishG2P::new(), &MandarinLexicon::new())
}

/// The tone a syllable's pitch contour draws (`tone_pitch`), or None for an untoned segment
fn tone_of(s: &Segment) -> Option<u8> {
    let p = s.pitch.as_ref()?;
    (1..=5).find(|&t| [None, Some(1), Some(2), Some(3), Some(4)].iter().any(|&prev| [false, true].iter().any(|&end| tone_pitch(t, prev, end) == *p)))
}

/// Each phrase's tones, in order
fn tones(text: &str) -> Vec<Vec<u8>> {
    phrases(text).iter().map(|p| p.segments.iter().filter_map(tone_of).collect()).collect()
}

/// F0 (Hz) of 30 ms of `x` around `t`, by autocorrelation (70-400 Hz)
fn f0_at(x: &[f32], t: f64) -> f64 {
    let n = (0.03 * FS) as usize;
    let a = (t * FS) as usize - n / 2;
    let w: Vec<f64> = x[a..a + n].iter().map(|v| *v as f64).collect();
    let ac = |lag: usize| (0..n - lag).map(|i| w[i] * w[i + lag]).sum::<f64>();
    let (lo, hi) = ((FS / 400.0) as usize, (FS / 70.0) as usize);
    let best = (lo..hi).max_by(|&p, &q| ac(p).partial_cmp(&ac(q)).unwrap()).unwrap();
    FS / best as f64
}

fn st(hz: f64) -> f64 {
    12.0 * (hz / BASE).log2()
}

/// Each `a` vowel's pitch (semitones from the base) at 15 %, 50 % and 90 % of it.
fn tone_shapes(text: &str) -> Vec<[f64; 3]> {
    let ph = phrases(text);
    let input: Vec<PhraseInput> = ph.iter().map(|p| PhraseInput { segments: p.segments.clone(), intonation: Some(p.intonation), pause: Some(p.pause) }).collect();
    let plan = plan_phrases(&input, &PlanOptions { body: "male".into(), t0: 0.3, f0: Some(BASE), ..Default::default() });
    let mut v = HumanVoice::new(FS, BODY_MALE, oversample_for(FS));
    v.set_source(&SourcePatch::f0(BASE));
    v.schedule(&plan.gestures);
    let mut out = vec![0f32; (FS * (plan.end + 0.3)) as usize];
    v.render(&mut out);
    plan.segments.iter().filter(|s| s.ipa == "a").map(|s| [0.15, 0.5, 0.9].map(|q| st(f0_at(&out, s.t0 + q * (s.t1 - s.t0))))).collect()
}

#[test]
fn the_four_tones_are_four_shapes() {
    let sh = tone_shapes("mā, má, mǎ, mà.");
    for (t, s) in sh.iter().enumerate() {
        println!("tone {}: {:5.1} {:5.1} {:5.1} st", t + 1, s[0], s[1], s[2]);
    }
    let [t1, t2, t3, t4] = [sh[0], sh[1], sh[2], sh[3]];
    // 1: high and level
    assert!(t1[0] > 5.0 && (t1[2] - t1[0]).abs() < 1.5, "tone 1 {t1:?}");
    // 2: rises by more than 3 semitones
    assert!(t2[2] - t2[0] > 3.0, "tone 2 {t2:?}");
    // 3: its middle is the lowest of all, below tone 1 by more than 6; at a phrase end it rises
    assert!(t1[1] - t3[1] > 6.0 && t3[1] < t2[0] && t3[2] - t3[1] > 3.0, "tone 3 {t3:?}");
    // 4: falls from high by more than 6
    assert!(t4[0] - t4[2] > 6.0 && t4[0] > 4.0, "tone 4 {t4:?}");
}

#[test]
fn sandhi_and_neutral_tones_reach_the_vowels() {
    // a third tone before a third is said as a second (nǐhǎo: ni2 hao3); xièxie's second is neutral
    // (xièxie alone is one tone, too little to tell from another language's word)
    assert_eq!(tones("nǐhǎo"), [[2, 3]]);
    assert_eq!(tones("xièxie nǐ"), [[4, 5, 3]]);
    // full tones are stressed, the neutral one is not (it is shorter)
    let stress: Vec<Option<u8>> = phrases("xièxie nǐ").iter().flat_map(|p| p.segments.iter().filter(|s| s.pitch.is_some()).map(|s| s.stress)).collect();
    assert_eq!(stress, [Some(1), Some(0), Some(1)]);
    // a syllable is a word: one word per syllable, and ？ makes a question
    let p = phrases("nǐhǎo ma5？");
    assert_eq!(p[0].words, ["nǐ", "hǎo", "ma5"]);
    assert_eq!(p[0].intonation, chimera::phonetics::Intonation::Question);
}

/// y- and w- are a spoken syllable's onset. Folded into the vowel (as singing keeps them), 叶 月 外
/// 物 一 ran on from the vowel before and SenseVoice heard nothing there, in 50-100 % of their
/// THCHS-30 sentences.
#[test]
fn y_and_w_start_a_spoken_syllable() {
    let ph = phrases("yè yuè wài wù yī yǒu wǒ");
    let ipa: Vec<&str> = ph.iter().flat_map(|p| p.segments.iter().map(|s| s.ipa.as_str())).collect();
    // 我 keeps its rounding into the vowel (w into an open ɔ was heard as 了)
    assert_eq!(ipa, ["j", "ɛ", "ɥ", "ɛ", "w", "aɪ", "w", "u̠", "j", "i", "j", "əʊ̠", "w", "u̠ɔ"]);
}

/// Every Mandarin vowel has a duration of its own. Without one a vowel fell back to 80 ms: 火's was
/// 74 ms where 老's was 204, and SenseVoice misheard 28 % of the syllables of THCHS-30 sentences
/// (14 % with them).
#[test]
fn every_mandarin_vowel_has_a_duration() {
    let text = "bā bō dē bī bū nǚ ér bāi bēi bāo dōu bān bēn bāng bēng dōng jiā bīe biāo diū biān bīn \
                jiāng bīng jiōng guā duō guāi duī duān dūn guāng wēng juē juān jūn zī zhī èr de5 \
                yā yē yuē wā wō wāi wēi yōu yāo yī wū yū yīn yíng yuán yún yōng yáng wáng wén";
    let ph = phrases(text);
    let missing: Vec<&str> = ph.iter().flat_map(|p| p.segments.iter()).filter(|s| s.pitch.is_some()).map(|s| s.ipa.as_str()).filter(|v| chimera::phonetics::durations::mandarin_inherent_ms(v).is_none()).collect();
    assert!(missing.is_empty(), "no duration: {missing:?}");
}

/// h is [h] (as [x], 花 火 黄 were heard as 瓜 果 光: the lips closed on the velar constriction before
/// the u medial) and l the clear [l̪] (drawn toward i, 李 刘 were heard as 以 有).
#[test]
fn h_and_l_keep_apart_from_g_and_y() {
    let ph = phrases("huā lǐ");
    let ipa: Vec<&str> = ph.iter().flat_map(|p| p.segments.iter().map(|s| s.ipa.as_str())).collect();
    assert_eq!(ipa, ["h", "u̠a", "l̪", "i"]);
}

/// A phrase's last syllable is its end whatever its rhyme: 好 (a diphthong) rises at a statement's end
/// as 马 does, and a question raises it. Its later half drew no tone, and as the phrase's last vowel
/// it took the end from the half that did: 你好。 ended low and level.
#[test]
fn a_diphthong_at_a_phrase_end_still_ends_it() {
    let rhyme = |text: &str| {
        let ph = phrases(text);
        let input: Vec<PhraseInput> = ph.iter().map(|p| PhraseInput { segments: p.segments.clone(), intonation: Some(p.intonation), pause: Some(p.pause) }).collect();
        let plan = plan_phrases(&input, &PlanOptions { body: "male".into(), t0: 0.3, f0: Some(BASE), ..Default::default() });
        let mut v = HumanVoice::new(FS, BODY_MALE, oversample_for(FS));
        v.set_source(&SourcePatch::f0(BASE));
        v.schedule(&plan.gestures);
        let mut out = vec![0f32; (FS * (plan.end + 0.3)) as usize];
        v.render(&mut out);
        let a = plan.segments.iter().find(|s| s.ipa == "a").unwrap();
        let u = plan.segments.iter().find(|s| s.ipa == "ʊ̠").unwrap();
        (st(f0_at(&out, (a.t0 + a.t1) / 2.0)), st(f0_at(&out, u.t0 + 0.85 * (u.t1 - u.t0))))
    };
    let (mid, end) = rhyme("nǐ hǎo.");
    assert!(end - mid > 3.0, "好。 {mid:.1} → {end:.1} st: no final rise");
    let (qmid, _) = rhyme("nǐ hǎo?");
    assert!(qmid - mid > 1.0, "好？ {qmid:.1} st against 好。 {mid:.1}: not raised");
}

/// Mandarin's own vowel durations are handed over by its front end, on the nucleus: plain IPA with
/// the same symbols keeps the shared table (the fallback 80 ms), so existing IPA Speak input is
/// unchanged.
#[test]
fn mandarin_vowel_durations_stay_out_of_the_shared_table() {
    for v in ["ɤ", "ɿ", "ʅ", "əʊ̠", "ia", "u̠a", "iaʊ̠"] {
        assert!(chimera::phonetics::durations::inherent_ms(v).is_none(), "{v} leaked into the shared table");
        assert!(chimera::phonetics::durations::mandarin_inherent_ms(v).is_some(), "{v} missing");
    }
    let de = phrases("dé lì");
    let e = de[0].segments.iter().find(|s| s.ipa == "ɤ").unwrap();
    assert_eq!(e.inherent_ms, Some([190.0, 70.0]));
}

/// A huge unbroken pinyin-looking token must not recurse once per syllable (it trapped the wasm
/// build): it is simply not pinyin.
#[test]
fn a_very_long_pinyin_token_is_not_split() {
    let ph = phrases(&"mā".repeat(10_000));
    assert!(ph.iter().all(|p| p.segments.iter().all(|s| s.pitch.is_none())));
}

/// When the voice returns after `cons`'s span (s): the start of the first 20 ms (2.5 ms steps)
/// whose autocorrelation peaks above 0.6 at 90-400 Hz
fn voice_onset_after(text: &str, cons: &str) -> f64 {
    let ph = phrases(text);
    let input: Vec<PhraseInput> = ph.iter().map(|p| PhraseInput { segments: p.segments.clone(), intonation: Some(p.intonation), pause: Some(p.pause) }).collect();
    let plan = plan_phrases(&input, &PlanOptions { body: "male".into(), t0: 0.3, f0: Some(BASE), ..Default::default() });
    let mut v = HumanVoice::new(FS, BODY_MALE, oversample_for(FS));
    v.set_source(&SourcePatch::f0(BASE));
    v.schedule(&plan.gestures);
    let mut out = vec![0f32; (FS * (plan.end + 0.3)) as usize];
    v.render(&mut out);
    let c = plan.segments.iter().find(|s| s.ipa == cons).unwrap();
    let n = (0.02 * FS) as usize;
    let voiced = |t: f64| {
        let a = (t * FS) as usize;
        let w: Vec<f64> = out[a..a + n].iter().map(|x| *x as f64).collect();
        let e = w.iter().map(|x| x * x).sum::<f64>() + 1e-12;
        let r = ((FS / 400.0) as usize..(FS / 90.0) as usize).map(|lag| (0..n - lag).map(|i| w[i] * w[i + lag]).sum::<f64>() / e).fold(f64::MIN, f64::max);
        r > 0.6
    };
    (0..40).map(|k| c.t1 - 0.01 + k as f64 * 0.0025).find(|t| voiced(*t)).unwrap() - c.t1
}

/// 方 饭 were heard as 憨 汉: the lips opened on folds still apart, an [h] 10 dB louder than the
/// [f], where THCHS-30's speakers' f runs level into the voice. The voice now comes 10 ms after the
/// lips open. By this measure (a 20 ms window, so it reads late) it was 35 ms, as s's 40 still is.
#[test]
fn f_runs_into_its_vowel_with_no_h() {
    for text in ["fā mā.", "fàn mǎ."] {
        let f = voice_onset_after(text, "f");
        assert!(f < 0.0275, "{text}: the voice returns {:.1} ms after f", 1000.0 * f);
    }
    assert!(voice_onset_after("sā mā.", "s") > 0.035, "s's voice onset moved");
}

/// `text` said by the male voice: the samples, and each planned segment's (ipa, t0, t1)
fn say_male(text: &str) -> (Vec<f32>, Vec<(String, f64, f64)>) {
    let ph = phrases(text);
    let input: Vec<PhraseInput> = ph.iter().map(|p| PhraseInput { segments: p.segments.clone(), intonation: Some(p.intonation), pause: Some(p.pause) }).collect();
    let plan = plan_phrases(&input, &PlanOptions { body: "male".into(), t0: 0.3, f0: Some(BASE), ..Default::default() });
    let mut v = HumanVoice::new(FS, BODY_MALE, oversample_for(FS));
    v.set_source(&SourcePatch::f0(BASE));
    v.schedule(&plan.gestures);
    let mut out = vec![0f32; (FS * (plan.end + 0.3)) as usize];
    v.render(&mut out);
    (out, plan.segments.iter().map(|s| (s.ipa.clone(), s.t0, s.t1)).collect())
}

/// The level (dB) of the 30 ms before `text`'s f against the middle 60 % of the vowel before it
fn before_f_re_vowel(text: &str) -> f64 {
    let (out, segs) = say_male(text);
    let i = segs.iter().position(|s| s.0 == "f").unwrap();
    let (&(_, t0, _), &(_, v0, v1)) = (&segs[i], &segs[i - 1]);
    let db = |a: f64, b: f64| {
        let (a, b) = ((a * FS) as usize, (b * FS) as usize);
        10.0 * (out[a..b].iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / (b - a) as f64).log10()
    };
    db(t0 - 0.03, t0) - db(v0 + 0.2 * (v1 - v0), v1 - 0.2 * (v1 - v0))
}

/// 走访 and 一饭 were heard as 则喊 and 一汉: the folds opened 15 ms before the f's span, before the
/// lip reached the teeth, so the voice died ~40 ms early into an open tract, an [h]. THCHS-30's
/// speakers voice on into their f (30-35 ms, MFA). The folds now open as the f forms.
#[test]
fn the_voice_runs_up_to_f() {
    for text in ["zǒu fǎng.", "yí fàn."] {
        let d = before_f_re_vowel(text);
        assert!(d > -6.0, "{text}: the 30 ms before the f are {d:.1} dB under the vowel");
    }
}

/// Latin words and numbers in a text with Mandarin are read by English Speak's reader: 42 is said,
/// and better is said as English Speak says it (its t a flap)
#[test]
fn english_inside_mandarin_is_english_speech() {
    let g2p = EnglishG2P::new();
    let english: Vec<String> = g2p.to_phrases("Better world 42.").iter().flat_map(|p| p.segments.iter().map(|s| s.ipa.clone())).collect();
    let mixed = phrases("nǐ hǎo. Better world 42.");
    let said: Vec<String> = mixed[1].segments.iter().map(|s| s.ipa.clone()).collect();
    assert_eq!(said, english);
    assert_eq!(mixed[1].words, ["better", "world", "forty", "two"]);
    // the toned words stay Mandarin
    assert_eq!(tones("nǐhǎo. Better world 42."), [vec![2, 3], vec![]]);
    // and English speech's rules go with them
    assert!(mixed[1].segments.iter().all(|s| s.english) && mixed[0].segments.iter().all(|s| !s.english));
}

/// The f0 targets the planner gives a phrase's toned syllables (label "tone"), in order.
fn tone_targets(text: &str) -> Vec<f64> {
    let ph = phrases(text);
    let input: Vec<PhraseInput> = ph.iter().map(|p| PhraseInput { segments: p.segments.clone(), intonation: Some(p.intonation), pause: Some(p.pause) }).collect();
    let plan = plan_phrases(&input, &PlanOptions { body: "male".into(), f0: Some(BASE), ..Default::default() });
    plan.gestures.iter().filter(|g| g.label.is_some_and(|l| l.as_str() == "tone")).filter_map(|g| g.targets.get(chimera::control::score::ControlKey::F0)).collect()
}

/// A phrase has one ending, its last vowel, and the front end and the planner agree on it: the
/// phrase-final third tone and a question's raise go to the same syllable. In hǎo hello? the whole
/// line is English (one English word keeps the others); in hǎo か? the kana's vowel ends the phrase,
/// so hǎo neither takes the final contour nor rises; in hǎo ん? the kana has no vowel, so hǎo does
/// both. ！？ and ？！ read alike.
#[test]
fn a_phrase_ends_once_on_its_last_vowel() {
    let pitch_of = |t: &str| phrases(t)[0].segments.iter().find_map(|s| s.pitch.clone());
    assert_eq!(pitch_of("hǎo か?"), Some(tone_pitch(3, None, false)));
    assert_eq!(tone_targets("hǎo か?"), tone_targets("hǎo か."));
    assert_eq!(pitch_of("hǎo ん?"), Some(tone_pitch(3, None, true)));
    let (q, s) = (tone_targets("hǎo ん?"), tone_targets("hǎo ん."));
    assert_eq!(q.len(), s.len());
    assert!(q.last().unwrap() > s.last().unwrap(), "the question raises hǎo: {q:?} vs {s:?}");
    let last_pitch = |t: &str| phrases(t)[0].segments.iter().rev().find_map(|s| s.pitch.clone());
    assert_eq!(last_pitch("nǐ hǎo?"), Some(tone_pitch(3, Some(2), true)));
    assert_eq!(pitch_of("hǎo hello?"), None);
    let intonations = |t: &str| phrases(t).iter().map(|p| p.intonation).collect::<Vec<_>>();
    assert_eq!(intonations("nǐ hǎo！？"), intonations("nǐ hǎo？！"));
    assert_eq!(intonations("nǐ hǎo？！"), [chimera::phonetics::Intonation::Question]);
}

/// Speak reads pinyin as Sing does: Xī’ān (a curly apostrophe) and ni3-hao3 (a hyphen) are two
/// syllables each (two typed words, so no third-tone sandhi between them, as in Sing)
#[test]
fn speak_reads_pinyin_as_sing_does() {
    assert_eq!(tones("Xī’ān"), [vec![1, 1]]);
    assert_eq!(tones("ni3-hao3"), [vec![3, 3]]);
}
