"""Makes the files next to it: a toy with the inputs and outputs of a real speech model.

It has learned nothing. A low tone gives one word, a high tone another, and the first window a third.
Needs `onnx` and `numpy`. Run it in this folder: python make.py
"""

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper as h
from onnx import numpy_helper

FLOAT, INT = T.FLOAT, T.INT64
TOKENS = ["<blk>", "<sos/eos>", "<unk>", "▁evet", "▁mer", "haba", "▁dünya"]
BLK, YES, LOW, REST, HIGH = 0, 3, 4, 5, 6


def save(name, nodes, inputs, outputs, constants, metadata=()):
    info = lambda items: [h.make_tensor_value_info(n, t, s) for n, t, s in items]
    graph = h.make_graph(
        nodes, name, info(inputs), info(outputs),
        [numpy_helper.from_array(np.asarray(v), k) for k, v in constants.items()],
    )
    model = h.make_model(graph, opset_imports=[h.make_opsetid("", 13)], ir_version=8)
    h.set_model_props(model, dict(metadata))
    onnx.checker.check_model(model)
    onnx.save(model, f"{name}.onnx")


n, size = h.make_node, len(TOKENS)
# How loud it is at 250 and at 3000 Hz says which word it is.
bands = np.zeros((80, size), np.float32)
bands[8, LOW] = 3.0
bands[53, HIGH] = 3.0
quiet = np.zeros(size, np.float32)
quiet[BLK] = 2.0
first = np.zeros(size, np.float32)
first[YES] = 1000.0
save(
    "encoder",
    [
        # Two of the eight frames of a step.
        n("Slice", ["x", "from", "to", "axis", "stride"], ["some"]),
        n("MatMul", ["some", "bands"], ["loud"]),
        n("Add", ["loud", "quiet"], ["words"]),
        # Only the very first window: later ones know that there was something before.
        n("Cast", ["processed_lens"], ["count"], to=FLOAT),
        n("Sub", ["one", "count"], ["new"]),
        n("Relu", ["new"], ["is_first"]),
        n("Mul", ["is_first", "first"], ["yes"]),
        n("Add", ["words", "yes"], ["heard"]),
        n("Add", ["heard", "cached"], ["encoder_out"]),
        n("Identity", ["cached"], ["new_cached"]),
        n("Add", ["processed_lens", "eight"], ["new_processed_lens"]),
    ],
    [("x", FLOAT, ["N", 10, 80]), ("cached", FLOAT, ["N", 1, size]), ("processed_lens", INT, ["N"])],
    [("encoder_out", FLOAT, ["N", 2, size]), ("new_cached", FLOAT, ["N", 1, size]),
     ("new_processed_lens", INT, ["N"])],
    {
        "from": np.array([0]), "to": np.array([8]), "axis": np.array([1]), "stride": np.array([4]),
        "bands": bands, "quiet": quiet, "first": first,
        "one": np.array([1.0], np.float32), "eight": np.array([8]),
    },
    {"T": "10", "decode_chunk_len": "8"},
)
# What must not follow: the word itself. After the first half of a word comes the other.
after = np.zeros((size, size), np.float32)
after[YES, YES] = -2000.0
after[LOW, REST] = 1000.0
after[REST, LOW] = after[HIGH, HIGH] = -1000.0
save(
    "decoder",
    [
        n("Clip", ["y", "zero"], ["known"]),
        n("Gather", ["known", "last", ], ["piece"], axis=1),
        n("Gather", ["after", "piece"], ["decoder_out"], axis=0),
    ],
    [("y", INT, ["N", 2])],
    [("decoder_out", FLOAT, ["N", size])],
    {"zero": np.array(0), "last": np.array(1), "after": after},
)
save(
    "joiner",
    [n("Add", ["encoder_out", "decoder_out"], ["logit"])],
    [("encoder_out", FLOAT, ["N", size]), ("decoder_out", FLOAT, ["N", size])],
    [("logit", FLOAT, ["N", size])],
    {},
)
with open("tokens.txt", "w", encoding="utf-8", newline="\n") as file:
    file.writelines(f"{piece} {at}\n" for at, piece in enumerate(TOKENS))
