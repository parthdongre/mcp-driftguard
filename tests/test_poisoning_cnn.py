import importlib.util
import unittest

TORCH_AVAILABLE = importlib.util.find_spec("torch") is not None


@unittest.skipUnless(TORCH_AVAILABLE, "optional PyTorch research dependency")
class PoisoningCnnTests(unittest.TestCase):
    def test_padding_does_not_change_score(self):
        import torch

        from driftguard.poisoning_cnn import PoisoningCNN

        model = PoisoningCNN().eval()
        short = torch.tensor([[62, 93, 106]])
        padded = torch.tensor([[62, 93, 106, 0, 0, 0]])
        torch.testing.assert_close(model(short), model(padded))

    def test_encoding_preserves_unicode_and_bounds_input(self):
        from driftguard.poisoning_cnn import MAX_BYTES, encode

        text = "é"
        self.assertEqual(encode(text).tolist()[:2], [b + 1 for b in text.encode()])
        self.assertEqual(encode("a" * (MAX_BYTES + 1)).numel(), MAX_BYTES)
