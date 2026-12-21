import pytest

from autoessay import key


def test_save_and_lookup_order(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    monkeypatch.setattr(key, "DOTENV", tmp_path / ".env")
    monkeypatch.delenv(key.ENV_NAME, raising=False)
    assert key.find_key() is None

    key.DOTENV.write_text('export OPENROUTER_API_KEY = "from-dotenv"\r\n')
    assert key.find_key()[0] == "from-dotenv"

    file = key.save_key("first")
    file.write_text("# note\n" + file.read_text())
    key.save_key("second")
    assert file.read_text() == "# note\nOPENROUTER_API_KEY=second\n"
    assert file.stat().st_mode & 0o777 == 0o600
    assert key.find_key() == ("second", str(file))

    monkeypatch.setenv(key.ENV_NAME, "from-environment")
    assert key.find_key()[0] == "from-environment"


def test_refuses_a_bad_paste(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    with pytest.raises(ValueError):
        key.save_key("two words")
