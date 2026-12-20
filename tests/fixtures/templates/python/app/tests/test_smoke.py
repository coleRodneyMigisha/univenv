"""Smoke test: checks that the core function works."""

from {{module}}.core import greet


def test_greet_says_hello():
    assert greet("Ada") == "Hello, Ada!"
