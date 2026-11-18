"""Check the evaluation-license date test and the service-account safeguard."""
import datetime
import importlib.util
import json
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "macos"))
spec = importlib.util.spec_from_file_location("pilot_bundle", ROOT / "macos/pilot_bundle.py")
bundle = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = bundle
spec.loader.exec_module(bundle)

with tempfile.TemporaryDirectory() as directory:
    fake_executable = Path(directory) / "driftguard-setup"
    fake_executable.write_text("")
    with patch.object(bundle.sys, "executable", str(fake_executable)):
        # A build without a license file is not limited.
        assert bundle.evaluation_ends() is None
        bundle.check_evaluation(datetime.date(2099, 1, 1))
        (Path(directory) / "license.json").write_text(json.dumps({"expires": "2026-12-31"}))
        assert bundle.evaluation_ends() == datetime.date(2026, 12, 31)
        bundle.check_evaluation(datetime.date(2026, 12, 31))  # the last day still works
        try:
            bundle.check_evaluation(datetime.date(2027, 1, 1))
        except ValueError as error:
            assert "expired on 2026-12-31" in str(error)
            assert "Existing installs keep working" in str(error)
        else:
            raise AssertionError("An expired build was allowed to install")

# The service account is only deleted when it is the one setup created.
def account(uid=450, shell="/usr/bin/false", home="/Library/DriftGuard/data"):
    return SimpleNamespace(pw_uid=uid, pw_shell=shell, pw_dir=home)

with patch.object(bundle, "director") as director:
    for foreign in (account(uid=501), account(uid=0), account(shell="/bin/zsh"), account(home="/Users/someone")):
        with patch.object(bundle.pwd, "getpwnam", return_value=foreign):
            try:
                bundle.remove_service_account()
            except ValueError as error:
                assert "left in place" in str(error)
            else:
                raise AssertionError(f"Deleted an account setup did not create: {foreign}")
    director.assert_not_called()
    with patch.object(bundle.pwd, "getpwnam", return_value=account()):
        assert bundle.remove_service_account() is True
    assert director.call_args_list[0].args == ("-delete", "/Users/_driftguard")
    with patch.object(bundle.pwd, "getpwnam", side_effect=KeyError):
        assert bundle.remove_service_account() is False

print("Verified the evaluation date check and the service-account safeguard.")
