"""Smoke test: settings read environment variables. Standard library only, no database."""

from app.settings import load_settings


def test_load_settings_reads_env(monkeypatch):
    monkeypatch.setenv("DATABASE_URL", "sqlite:///:memory:")
    monkeypatch.setenv("CORS_ORIGINS", "http://a.test, http://b.test")
    s = load_settings()
    assert s.database_url == "sqlite:///:memory:"
    assert s.cors_origins == ["http://a.test", "http://b.test"]
