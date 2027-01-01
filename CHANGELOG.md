# Changelog

## 2.5.1

- Enabled automatic Vulkan GPU acceleration on Windows (NVIDIA, AMD and Intel GPUs) for offline Cohere Transcribe 2 transcription, with automatic CPU fallback on computers without a Vulkan GPU.
- Added an auto-generated model comparison diagram in the README covering price, speed, accuracy and language support.

## 2.5.0

- Replaced the offline Whisper engine with Cohere Transcribe 2 (running natively through transcribe.cpp with Metal on Apple Silicon), delivering much higher accuracy, faster transcription, and seamless code-switching across 14 languages.
- All four offline models in Settings are now downloadable Cohere Transcribe 2 models, from the compact 335 MB Nano model up to the recommended 2.35 GB 8-bit model.
- Added a built-in loopback transcription endpoint so local companion apps on the same computer can reuse the downloaded offline model automatically without running a separate server.

## 2.4.0

- All cloud engines now run through OpenRouter, so one OpenRouter API key works for MAI-Transcribe 2.5, Universal-3.6 Pro, Scribe v3, GPT Transcribe and Step-Audio 3 ASR. Add your OpenRouter API key once at the top of the Cloud tab in Settings.
- MAI-Transcribe 2.5, Universal-3.6 Pro and Scribe v3 use OpenRouter's Zero Data Retention routing.
- AssemblyAI is updated to Universal-3.6 Pro.
- The recording overlay waveform is now drawn on a canvas for smoother animation and lower CPU use while dictating.

## 2.3.1

- Recording starts immediately when you press ⌥Space instead of waiting for media playback to check and pause, so your first words are no longer cut off.
- ⌥Esc is now only captured while you are recording, so it keeps working normally in other Mac apps the rest of the time.
- Fixed built-in microphone detection on non-English macOS systems and non-MacBook Macs, and fixed microphone selection when an audio device shares its name between input and output.
- Fixed rapid double-presses of ⌥Space cancelling or overlapping a transcription in progress.
- Made the menu bar, Settings, History playback and cancelling a recording more responsive by avoiding unnecessary work on the main thread.
- Repeat offline Whisper dictations are faster and use less memory turnover by reusing the loaded transcription state until the idle unload timer runs out.

## 2.3.0

- New setting: Languages you speak. Pick the languages you dictate in, and Scribe, Universal-3.5 Pro and GPT Transcribe only choose between them, so your speech is less often mistaken for a similar language. MAI-Transcribe-2.5 cannot be limited this way and keeps detecting the language by itself.
- Engines that use your languages are marked in Settings.
- History now shows MAI-Transcribe-2.5 and Scribe v3 as the engine of new recordings, instead of the previous model names.

## 2.2.0

- MAI-Transcribe now uses Microsoft's newest model, MAI-Transcribe-2.5, which understands 65 languages. Your Azure key and endpoint keep working.
- Scribe now uses ElevenLabs' newest model, Scribe v3, with fewer mistakes at the same price. Your ElevenLabs key keeps working.

## 2.1.0

- New cloud engine: GPT Transcribe by OpenAI. It handles several languages in one recording and uses your dictionary. Add your OpenAI API key in Settings under Cloud.
- Fixed Whisper sometimes leaving out whole passages of longer dictations when you have words in your dictionary.

## 2.0.2

- Fixed the microphone staying on after you finished dictating, which made macOS show it in use even while you were not recording. It now turns off as soon as you stop or cancel a recording.

## 2.0.1

- You can now drag the recording window anywhere while you talk, so it never covers what you are looking at. Your words are still pasted into the app you were typing in.

## 2.0.0

- Speech to Text now runs on Windows and Linux as well as macOS.
- Rewrite before pasting: a language model can clean up what you said, or turn it into an email, a chat message or a prompt for an AI. Use a model on your own computer, or your own key for a cloud model.
- Per-app profiles: the app you are typing in decides the engine, the rewrite style and the model. A casual message in Slack, a clear prompt in your terminal, a proper email in Mail. Available on macOS and Windows.
- Much lighter on memory. Whisper loads when you press the hotkey and unloads after 5 minutes without dictation, instead of keeping about 2 GB in memory all the time.
- No more Keychain prompts. API keys are kept in an encrypted file that only opens on your computer.
- The Engine menu marks engines on your computer in green and cloud engines in orange.
- Upgrading from version 1 keeps your settings and API keys.

## 1.1.1

- Settings shows which version of the app you are running.
- If you build the app yourself with an Apple Development certificate, macOS now keeps the Microphone and Accessibility permissions after each rebuild.

## 1.1.0

- New cloud engine: Step-Audio 3 ASR from StepFun. It understands English, Spanish, French, Chinese, Japanese and Korean, but not German, and you pick the spoken language yourself in Settings.

## 1.0.1

- First open-source release.
- Settings starts with one simple choice: On this Mac or Cloud. Cloud providers only appear once you pick Cloud, and each one is clearly marked as uploading your audio.
