"""Settings read from environment variables. Standard library only."""

import os
from dataclasses import dataclass, field


@dataclass
class Settings:
    database_url: str = "sqlite:///./app.db"
    cors_origins: list[str] = field(default_factory=lambda: ["http://localhost:5173"])


def load_settings() -> Settings:
    """Read DATABASE_URL and CORS_ORIGINS, falling back to the defaults above."""
    origins = os.environ.get("CORS_ORIGINS", "http://localhost:5173")
    return Settings(
        database_url=os.environ.get("DATABASE_URL", "sqlite:///./app.db"),
        cors_origins=[o.strip() for o in origins.split(",") if o.strip()],
    )


settings = load_settings()
