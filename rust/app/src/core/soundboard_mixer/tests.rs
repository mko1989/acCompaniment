use super::*;

fn stereo(samples: &[f32]) -> Arc<[f32]> {
    Arc::from(samples.to_vec())
}

#[test]
fn js_min_max_propagate_nan_and_order_zeros() {
    assert!(js_max(0.0, f64::NAN).is_nan());
    assert!(js_min(f64::NAN, 1.0).is_nan());
    assert!(js_max(-0.0, 0.0).is_sign_positive());
    assert!(js_min(0.0, -0.0).is_sign_negative());
}

#[test]
fn both_sides_to_one_output_fold_at_half() {
    let mut m = Mixer::new(1000.0, 2.0);
    let opts = PlayOptions {
        output_patch: Some(vec![Some(0.0), Some(0.0)]),
        ..PlayOptions::default()
    };
    m.play_cue("a", stereo(&[0.5, 0.25, 0.5, 0.25]), &opts);
    let mut out = [0.0f32; 4];
    m.render(&mut out, 2, 2);
    assert_eq!(out, [0.375, 0.0, 0.375, 0.0]);
}

#[test]
fn last_voice_ending_completes_the_cue_once() {
    let mut m = Mixer::new(1000.0, 2.0);
    m.play_cue("a", stereo(&[0.1, 0.1]), &PlayOptions::default());
    let layered = PlayOptions {
        new_instance: true,
        ..PlayOptions::default()
    };
    m.play_cue("a", stereo(&[0.1, 0.1, 0.1, 0.1]), &layered);
    let mut out = [0.0f32; 8];
    m.render(&mut out, 4, 2);
    assert_eq!(
        m.events(),
        [MixerEvent::Complete {
            cue_id: "a".into(),
            reason: "completed"
        }]
    );
    assert!(!m.has_cue("a"));
}

#[test]
fn non_finite_samples_are_silenced_on_both_sides() {
    let mut m = Mixer::new(1000.0, 2.0);
    m.play_cue(
        "a",
        stereo(&[f32::NAN, f32::INFINITY]),
        &PlayOptions::default(),
    );
    let mut out = [0.0f32; 2];
    m.render(&mut out, 1, 2);
    assert_eq!(out, [0.0, 0.0]);
}
