"""Database engine and sessions. The database URL comes from settings."""

from sqlalchemy import create_engine
from sqlalchemy.orm import DeclarativeBase, sessionmaker

from app.settings import settings


class Base(DeclarativeBase):
    """Parent class for all database tables."""


# SQLite needs this flag when the API uses several threads.
connect_args = {"check_same_thread": False} if settings.database_url.startswith("sqlite") else {}
engine = create_engine(settings.database_url, connect_args=connect_args)
SessionLocal = sessionmaker(bind=engine, autoflush=False)


def get_db():
    """FastAPI dependency: give each request its own session, then close it."""
    db = SessionLocal()
    try:
        yield db
    finally:
        db.close()
