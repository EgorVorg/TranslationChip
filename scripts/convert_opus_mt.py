import sys

import transformers.modeling_utils

# Helsinki-NLP/opus-mt-en-ru ships a legacy (pre-PyTorch 1.6) pickle checkpoint.
# transformers loads .bin files with weights_only=True by default, which rejects
# legacy checkpoints on torch >= 2.6. This model is trusted, so load it with
# weights_only=False during the one-time conversion.
_original_load_state_dict = transformers.modeling_utils.load_state_dict


def _load_state_dict(*args, **kwargs):
    kwargs["weights_only"] = False
    return _original_load_state_dict(*args, **kwargs)


transformers.modeling_utils.load_state_dict = _load_state_dict

from ctranslate2.converters import TransformersConverter

out = sys.argv[1]
conv = TransformersConverter(
    "Helsinki-NLP/opus-mt-en-ru",
    copy_files=["source.spm", "target.spm"],
)
conv.convert(out, quantization="int8", force=True)
