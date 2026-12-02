"""Voice audition: the same English and Urdu lines spoken by each candidate
offline model, so the owner can choose by ear before anything ships.

Every candidate is tried on its own; one failing never stops the others.
Writes <out>/<name>.wav and prints a line per sample with its timing.
"""

import glob
import inspect
import os
import subprocess
import sys
import time
import traceback

OUT = sys.argv[2] if len(sys.argv) > 2 else "out"
WHICH = sys.argv[1] if len(sys.argv) > 1 else "all"

EN = {
    "core": "Hey, good morning! I had a look at your notes, and honestly, you're closer than you think. Want me to walk you through it?",
}
UR = {
    "core": "جی بالکل، کوئی مسئلہ نہیں۔ آپ آرام سے بتائیں، میں سن رہا ہوں۔ ہم مل کر اس کا حل نکال لیں گے۔",
}


def done(name, started, path):
    import soundfile as sf

    info = sf.info(path)
    took = time.time() - started
    print(f"SAMPLE {name}: {info.duration:.1f} s of audio in {took:.1f} s", flush=True)


def attempt(name, fn):
    try:
        fn()
    except Exception:  # keep going: one model failing must not hide the rest
        print(f"FAILED {name}", flush=True)
        traceback.print_exc()


# --- Indic Parler-TTS (Apache-2.0; Urdu + English; voice described in words)
def parler():
    import soundfile as sf
    import torch
    from parler_tts import ParlerTTSForConditionalGeneration
    from transformers import AutoTokenizer

    repo = "ai4bharat/indic-parler-tts"
    model = ParlerTTSForConditionalGeneration.from_pretrained(repo).eval()
    tok = AutoTokenizer.from_pretrained(repo)
    desc_tok = AutoTokenizer.from_pretrained(model.config.text_encoder._name_or_path)
    who = {
        "core": "A young speaker in their twenties with a clear, bright, warm and calm voice speaks naturally and casually at a moderate pace, like chatting with a close friend. The recording is very clear and close-sounding, with no background noise.",
    }
    for lang, lines in (("ur", UR), ("en", EN)):
        for agent, text in lines.items():
            def one(agent=agent, text=text, lang=lang):
                started = time.time()
                torch.manual_seed(7)
                d = desc_tok(who[agent], return_tensors="pt")
                p = tok(text, return_tensors="pt")
                with torch.no_grad():
                    gen = model.generate(
                        input_ids=d.input_ids,
                        attention_mask=d.attention_mask,
                        prompt_input_ids=p.input_ids,
                        prompt_attention_mask=p.attention_mask,
                    )
                path = f"{OUT}/parler-{lang}-{agent}.wav"
                sf.write(path, gen.cpu().numpy().squeeze(), model.config.sampling_rate)
                done(f"parler-{lang}-{agent}", started, path)

            attempt(f"parler-{lang}-{agent}", one)


# --- Piper Urdu voices (MIT; small; same engine family as our Kokoro helper)
def piper():
    from huggingface_hub import snapshot_download

    voices = {
        "core": ("IhorShevchuk/piper-voice-ur-fasih", "fasih"),
    }
    for agent, (repo, label) in voices.items():
        def one(agent=agent, repo=repo, label=label):
            d = snapshot_download(repo, allow_patterns=["*.onnx", "*.onnx.json", "*.md", "LICENSE*"])
            models = sorted(glob.glob(f"{d}/**/*.onnx", recursive=True))
            print(f"{label}: {models}", flush=True)
            started = time.time()
            path = f"{OUT}/piper-ur-{agent}-{label}.wav"
            subprocess.run(
                [sys.executable, "-m", "piper", "-m", models[-1], "-f", path],
                input=UR[agent].encode(),
                check=True,
            )
            done(f"piper-ur-{agent}-{label}", started, path)

        attempt(f"piper-ur-{agent}", one)


# --- Qwen3-TTS CustomVoice (Apache-2.0; English; spoken style from an instruction)
def qwen():
    from mlx_audio.tts.generate import generate_audio

    accepts = set(inspect.signature(generate_audio).parameters)
    print("generate_audio accepts:", sorted(accepts), flush=True)
    repo = os.environ.get("QWEN_TTS", "mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-8bit")
    style = {
        "core": ("Ryan", "Speak like a warm, relaxed partner: natural, calm, and clear, never like an announcer."),
    }
    for agent, (voice, instruct) in style.items():
        def one(agent=agent, voice=voice, instruct=instruct):
            started = time.time()
            prefix = f"{OUT}/qwen-en-{agent}"
            kw = {"text": EN[agent], "model": repo, "voice": voice, "instruct": instruct,
                  "lang_code": "english", "file_prefix": prefix, "audio_format": "wav",
                  "join_audio": True, "verbose": False}
            if "model" not in accepts and "model_path" in accepts:
                kw["model_path"] = kw.pop("model")
            generate_audio(**{k: v for k, v in kw.items() if k in accepts})
            made = sorted(glob.glob(f"{prefix}*.wav"))
            os.replace(made[0], f"{prefix}.wav")
            done(f"qwen-en-{agent}", started, f"{prefix}.wav")

        attempt(f"qwen-en-{agent}", one)


# The same Urdu lines in Devanagari: spoken Urdu and Hindi are one language,
# and these models read Hindi script.
HI = {
    "core": "जी बिल्कुल, कोई मसला नहीं। आप आराम से बताइए, मैं सुन रहा हूँ। हम मिल कर इसका हल निकाल लेंगे।",
}
YOUNG = {
    "core": "A young speaker in their twenties, warm, clear and calm voice, relaxed and natural",
}


# --- VoxCPM2 (Apache-2.0; 30 languages incl. Hindi; voice designed from words)
def voxcpm():
    import soundfile as sf
    from voxcpm import VoxCPM

    model = VoxCPM.from_pretrained("openbmb/VoxCPM2", load_denoiser=False)
    for lang, lines in (("hi", HI), ("en", EN), ("ur", UR)):
        for agent, text in lines.items():
            def one(agent=agent, text=text, lang=lang):
                started = time.time()
                wav = model.generate(text=f"({YOUNG[agent]}){text}", cfg_value=2.0, inference_timesteps=10)
                path = f"{OUT}/voxcpm-{lang}-{agent}.wav"
                sf.write(path, wav, model.tts_model.sample_rate)
                done(f"voxcpm-{lang}-{agent}", started, path)

            attempt(f"voxcpm-{lang}-{agent}", one)


# --- Chatterbox Multilingual v3 (MIT; Hindi + English; built-in voice)
def chatterbox():
    import torchaudio as ta
    from chatterbox.mtl_tts import ChatterboxMultilingualTTS

    try:
        model = ChatterboxMultilingualTTS.from_pretrained(device="cpu", t3_model="v3")
    except TypeError:
        model = ChatterboxMultilingualTTS.from_pretrained(device="cpu")
    for lang, lines in (("hi", HI), ("en", EN)):
        for agent, text in lines.items():
            def one(agent=agent, text=text, lang=lang):
                started = time.time()
                wav = model.generate(text, language_id=lang)
                path = f"{OUT}/chatterbox-{lang}-{agent}.wav"
                ta.save(path, wav, model.sr)
                done(f"chatterbox-{lang}-{agent}", started, path)

            attempt(f"chatterbox-{lang}-{agent}", one)


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    {"parler": parler, "piper": piper, "qwen": qwen, "voxcpm": voxcpm, "chatterbox": chatterbox}[WHICH]()
