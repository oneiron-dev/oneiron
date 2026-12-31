"""The model: a small transformer that reads tokens and scores the next token at every place. Its sizes are settings.

`config.json` of a result holds the arguments of `LanguageModel`. `model.safetensors` holds its tensors, all F32.
"""

import json

import torch
from torch import nn
from torch.nn import functional as F


class Block(nn.Module):
    """One layer: each place looks back over the places up to its own, then a small network works on each place."""

    def __init__(self, width, heads, dropout):
        super().__init__()
        self.heads, self.dropout = heads, dropout
        self.attention_norm = nn.LayerNorm(width)
        self.attention = nn.Linear(width, 3 * width)
        self.attention_out = nn.Linear(width, width)
        self.network_norm = nn.LayerNorm(width)
        self.network = nn.Linear(width, 4 * width)
        self.network_out = nn.Linear(4 * width, width)

    def forward(self, x):
        batch, length, width = x.shape
        drop = self.dropout if self.training else 0.0
        query, key, value = (
            part.view(batch, length, self.heads, -1).transpose(1, 2)
            for part in self.attention(self.attention_norm(x)).chunk(3, dim=-1)
        )
        seen = F.scaled_dot_product_attention(query, key, value, dropout_p=drop, is_causal=True)
        x = x + F.dropout(self.attention_out(seen.transpose(1, 2).reshape(batch, length, width)), drop)
        return x + F.dropout(self.network_out(F.gelu(self.network(self.network_norm(x)))), drop)


class LanguageModel(nn.Module):
    """`vocabulary` tokens, at most `context` of them read at once, `layers` blocks of `heads` heads, `width` wide."""

    def __init__(self, vocabulary, context, layers, heads, width, dropout):
        super().__init__()
        if width % heads:
            raise ValueError(f"the model's width {width} is not a multiple of its heads {heads}")
        self.dropout = dropout
        self.tokens = nn.Embedding(vocabulary, width)
        self.places = nn.Embedding(context, width)
        self.blocks = nn.ModuleList(Block(width, heads, dropout) for _ in range(layers))
        self.norm = nn.LayerNorm(width)
        for module in self.modules():
            if isinstance(module, (nn.Linear, nn.Embedding)):
                nn.init.normal_(module.weight, std=0.02)
            if isinstance(module, nn.Linear):
                nn.init.zeros_(module.bias)

    def forward(self, ids):
        """The scores of every token of the vocabulary as the next one, at each place of `ids` (batch, length)."""
        x = self.tokens(ids) + self.places(torch.arange(ids.shape[1], device=ids.device))
        x = F.dropout(x, self.dropout if self.training else 0.0)
        for block in self.blocks:
            x = block(x)
        return F.linear(self.norm(x), self.tokens.weight)  # the table that reads a token also scores it


def weights(model):
    """The model's tensors as the bytes of a safetensors file: each F32, in the order of their names."""
    header, parts, end = {}, [], 0
    for name, tensor in sorted(model.state_dict().items()):
        data = tensor.to("cpu", torch.float32).contiguous().numpy().tobytes()
        header[name] = {"dtype": "F32", "shape": list(tensor.shape), "data_offsets": [end, end + len(data)]}
        parts.append(data)
        end += len(data)
    head = json.dumps(header, separators=(",", ":")).encode()
    head += b" " * (-len(head) % 8)
    return len(head).to_bytes(8, "little") + head + b"".join(parts)


def read_weights(path):
    """The tensors of a safetensors file that holds F32 alone, by their names."""
    data = path.read_bytes()
    start = 8 + int.from_bytes(data[:8], "little")
    try:
        header = json.loads(data[8:start])
        header.pop("__metadata__", None)
        if any(entry["dtype"] != "F32" for entry in header.values()):
            raise ValueError("a tensor that is not F32")
        tensors = {}
        for name, entry in header.items():
            first, end = entry["data_offsets"]
            values = torch.frombuffer(bytearray(data[start + first : start + end]), dtype=torch.float32)
            tensors[name] = values.reshape(entry["shape"])
        return tensors
    except (ValueError, KeyError, TypeError, AttributeError, RuntimeError) as error:
        raise ValueError(f"{path}: not the weights train.py writes: {error}") from None
