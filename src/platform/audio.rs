//! 預設輸出裝置的音量（IMPLEMENTATION.md 7.3），使用專用的 COM 執行緒。

use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{Endpoints::*, *},
        System::Com::*,
    },
    core::PCWSTR,
};
use windows_core::implement;

const STEP: f32 = 0.02;

#[derive(Clone, Copy, PartialEq)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
}

enum Message {
    /// 滾輪一格；正值調大。
    Step(f32),
    ToggleMute,
    VolumeChanged,
    DeviceChanged,
}

#[derive(Clone)]
pub struct Audio(Sender<Message>);

impl Audio {
    pub fn step(&self, up: bool) {
        let _ = self.0.send(Message::Step(if up { STEP } else { -STEP }));
    }

    pub fn toggle_mute(&self) {
        let _ = self.0.send(Message::ToggleMute);
    }
}

/// `publish` 收到 `None` 代表沒有音訊裝置；回傳 `false` 時結束。
pub fn start(publish: impl FnMut(Option<Volume>) -> bool + Send + 'static) -> Audio {
    let (sender, receiver) = mpsc::channel();
    let callbacks = sender.clone();
    thread::spawn(move || {
        if let Err(error) = run(callbacks, receiver, publish) {
            tracing::warn!("無法讀取音量：{error}");
        }
    });
    Audio(sender)
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback(Sender<Message>);

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        let _ = self.0.send(Message::VolumeChanged);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceCallback(Sender<Message>);

impl IMMNotificationClient_Impl for DeviceCallback_Impl {
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows_core::Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Message::DeviceChanged);
        }
        Ok(())
    }

    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows_core::Result<()> {
        Ok(())
    }
}

/// 目前的預設裝置；drop 時解除通知。
struct Endpoint {
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn open(devices: &IMMDeviceEnumerator, sender: &Sender<Message>) -> Option<Self> {
        // SAFETY: 在已初始化 COM 的執行緒呼叫。
        unsafe {
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let callback: IAudioEndpointVolumeCallback = VolumeCallback(sender.clone()).into();
            volume.RegisterControlChangeNotify(&callback).ok()?;
            Some(Self { volume, callback })
        }
    }

    fn read(&self) -> windows_core::Result<Volume> {
        // SAFETY: 介面有效。
        unsafe {
            Ok(Volume {
                percent: (self.volume.GetMasterVolumeLevelScalar()? * 100.0).round() as u8,
                muted: self.volume.GetMute()?.as_bool(),
            })
        }
    }

    fn apply(&self, message: &Message) -> windows_core::Result<()> {
        // SAFETY: 介面有效；事件內容可為 null。
        unsafe {
            match *message {
                Message::Step(step) => {
                    let level = self.volume.GetMasterVolumeLevelScalar()?;
                    self.volume.SetMasterVolumeLevelScalar(
                        (level + step).clamp(0.0, 1.0),
                        std::ptr::null(),
                    )
                }
                Message::ToggleMute => {
                    let muted = self.volume.GetMute()?.as_bool();
                    self.volume.SetMute(!muted, std::ptr::null())
                }
                Message::VolumeChanged | Message::DeviceChanged => Ok(()),
            }
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: 解除 `open` 註冊的同一個 callback。
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
    }
}

fn run(
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    mut publish: impl FnMut(Option<Volume>) -> bool,
) -> windows_core::Result<()> {
    // SAFETY: 這條執行緒專供 COM 使用，直到行程結束。
    let devices: IMMDeviceEnumerator = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?
    };
    let client: IMMNotificationClient = DeviceCallback(sender.clone()).into();
    // SAFETY: client 與本函式同壽命，離開前解除。
    unsafe { devices.RegisterEndpointNotificationCallback(&client)? };

    let mut endpoint = Endpoint::open(&devices, &sender);
    let mut published = None;
    loop {
        let volume = endpoint.as_ref().and_then(|endpoint| endpoint.read().ok());
        if published != Some(volume) {
            published = Some(volume);
            if !publish(volume) {
                break;
            }
        }
        let Ok(message) = receiver.recv() else {
            break;
        };
        if matches!(message, Message::DeviceChanged) {
            // 先解除舊裝置的通知。
            drop(endpoint.take());
            endpoint = Endpoint::open(&devices, &sender);
        } else if let Some(current) = &endpoint
            && let Err(error) = current.apply(&message)
        {
            tracing::warn!("無法調整音量：{error}");
        }
    }
    // SAFETY: 解除上面註冊的同一個 client。
    unsafe { devices.UnregisterEndpointNotificationCallback(&client) }
}
