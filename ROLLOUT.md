# Rollout, day 6 (19 December 2026)

## Survey
22 environments found under `~/Code` and `~/Documents`. Every dry run against an empty store showed no
net saving on its own; sharing only appears once several are adopted.

## Adopted (13), each with the same imports before and after
snakeGame, code_buddy_code, learning py, .venv310, django-venv, notion-personal-hq, NetDoctor,
intern-check-in/backend, study_site/backend, ucaa_venv, dayGlass, handsOn_ml, research_prototype

## Left alone
| venv | why |
|---|---|
| `pytorch/.venv` | `snakeGame` borrows torch from it through `borrowed_torch_env.pth`; restored from backup |
| `tea/.venv` | `tea` was running |
| `.venv311`, `neural-networks-and-deep-learning/.venv` (3.6) | the "last" round |
| `.venv314`, `mwalimu`, `donut` | not in the rollout plan |

## Bugs the rollout found (both fixed)
1. pip lists some `__pycache__` folders in RECORD; copying one failed the whole adoption.
2. Emptied `*.dist-info` folders stayed during the import test and hid the pod's metadata, so packages that
   read their own version failed and the adoption was undone.

## Numbers
`univenv stats` after adopting: 18 projects (13 adopted here, 5 that already used the store), 4.1 GB without
univenv, 464 MB saved. Free disk went from 24 GB to 21 GB while 2.5 GB of backups are kept in
`~/univenv-backups`.
