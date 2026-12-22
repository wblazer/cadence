use super::*;
use cpal::SampleFormat;

#[test]
fn driver_failures_give_a_recovery_step_not_a_backend_dump() {
    for (kind, hint) in [
        (ErrorKind::PermissionDenied, "permissions"),
        (ErrorKind::DeviceBusy, "busy"),
        (ErrorKind::DeviceNotAvailable, "Reconnect"),
        (ErrorKind::UnsupportedConfig, "Auto"),
    ] {
        let err = anyhow::Error::new(cpal::Error::with_message(kind, "driver internals"))
            .context("Opening");
        assert!(explain(&err).contains(hint));
        assert!(!explain(&err).contains("driver internals"));
    }
}

fn format(channels: u16, rate: u32) -> SupportedStreamConfigRange {
    SupportedStreamConfigRange::new(
        channels,
        rate,
        rate,
        SupportedBufferSize::Range { min: 64, max: 2048 },
        SampleFormat::F32,
    )
}

#[test]
fn explicit_channels_never_silently_change() {
    assert_eq!(Channels::Auto.indices(1).unwrap(), [0, 0]);
    assert_eq!(Channels::Auto.indices(8).unwrap(), [0, 1]);
    assert_eq!(Channels::Stereo(3).indices(8).unwrap(), [2, 3]);
    assert_eq!(Channels::Mono(8).indices(8).unwrap(), [7, 7]);
    for invalid in [
        Channels::Mono(0),
        Channels::Mono(5),
        Channels::Stereo(4),
        Channels::Stereo(u16::MAX),
    ] {
        assert!(invalid.indices(4).is_err());
    }
    let formats = [format(2, 44100), format(8, 48000), format(4, 48000)];
    assert_eq!(
        choose_format(formats.into_iter(), 3, None)
            .unwrap()
            .channels(),
        4
    );
    assert_eq!(
        choose_format(formats.into_iter(), 5, None)
            .unwrap()
            .channels(),
        8
    );
    assert!(choose_format(formats.into_iter(), 9, None).is_none());
    assert!(choose_format(formats.into_iter(), 1, Some(96000)).is_none());
    assert_eq!(
        choose_format(formats.into_iter(), 1, Some(44100))
            .unwrap()
            .channels(),
        2
    );
}

#[test]
fn profiles_fall_back_only_on_unsupported_formats() {
    let fixed = BufferSize::Fixed;
    for (channels, rate, profile, expected) in [
        (
            2,
            48000,
            Profile::Live,
            vec![fixed(128), fixed(256), BufferSize::Default],
        ),
        (
            1,
            44100,
            Profile::Live,
            vec![fixed(128), fixed(256), BufferSize::Default],
        ),
        (
            4,
            48000,
            Profile::Live,
            vec![fixed(256), BufferSize::Default],
        ),
        (
            2,
            96000,
            Profile::Live,
            vec![fixed(256), BufferSize::Default],
        ),
        (
            2,
            48000,
            Profile::Normal,
            vec![fixed(256), BufferSize::Default],
        ),
        (
            2,
            48000,
            Profile::Mix,
            vec![fixed(512), fixed(256), BufferSize::Default],
        ),
    ] {
        let spec = format(channels, rate).with_max_sample_rate();
        let mut sizes = Vec::new();
        open(&spec, profile, |config| {
            sizes.push(config.buffer_size);
            if config.buffer_size == BufferSize::Default {
                Ok(())
            } else {
                Err(cpal::Error::new(ErrorKind::UnsupportedConfig))
            }
        })
        .unwrap();
        assert_eq!(sizes, expected);
        for kind in [
            ErrorKind::DeviceBusy,
            ErrorKind::PermissionDenied,
            ErrorKind::DeviceNotAvailable,
        ] {
            let mut attempts = 0;
            assert_eq!(
                open(&spec, profile, |_| {
                    attempts += 1;
                    Err::<(), _>(cpal::Error::new(kind))
                })
                .unwrap_err()
                .kind(),
                kind
            );
            assert_eq!(attempts, 1);
        }
    }
}
