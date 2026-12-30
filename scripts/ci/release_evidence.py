#!/usr/bin/env python3

import argparse
from datetime import datetime, timedelta, timezone
import json
import subprocess
import sys

MAIN_WORKFLOWS = (
    "ci.yml",
    "clickhouse-integration.yml",
    "mongodb-integration.yml",
    "redis-integration.yml",
    "cassandra-integration.yml",
    "influxdb-integration.yml",
    "elasticsearch-integration.yml",
    "dynamodb-integration.yml",
    "codeql.yml",
    "compatible-servers-integration.yml",
    "coverage.yml",
    "database-integration.yml",
    "duckdb-integration.yml",
    "linux.yml",
    "mutation.yml",
    "network-matrix.yml",
    "oracle-integration.yml",
    "performance.yml",
    "sqlserver-integration.yml",
    "windows.yml",
)
WEEKLY_WORKFLOWS = ("dynamic-analysis.yml", "fuzz.yml")
WEEKLY_EVENTS = {"schedule", "workflow_dispatch"}
MAXIMUM_AGE = timedelta(days=10)


def newest(runs):
    return max(runs, key=lambda run: run["run_number"], default=None)


def outcome(run):
    result = run["conclusion"] if run["status"] == "completed" else run["status"]
    return f"{result}: {run['html_url']}"


def main_finding(workflow, runs, commit):
    run = newest(
        [
            run
            for run in runs
            if run["head_sha"] == commit
            and run["event"] == "push"
            and run["head_branch"] == "main"
        ]
    )
    if run is None:
        return f"{workflow}: no run on main for commit {commit}"
    if run["status"] != "completed" or run["conclusion"] != "success":
        return f"{workflow}: the run on main is not green, {outcome(run)}"
    return None


def weekly_finding(workflow, runs, now):
    run = newest(
        [
            run
            for run in runs
            if run["event"] in WEEKLY_EVENTS
            and run["head_branch"] == "main"
            and run["status"] == "completed"
        ]
    )
    if run is None:
        return f"{workflow}: no completed weekly run on main"
    if run["conclusion"] != "success":
        return f"{workflow}: the newest weekly run is not green, {outcome(run)}"
    if now - datetime.fromisoformat(run["created_at"]) > MAXIMUM_AGE:
        return (
            f"{workflow}: the newest weekly run is older than "
            f"{MAXIMUM_AGE.days} days, {run['html_url']}"
        )
    return None


def github_runs(repo, workflow, query):
    result = subprocess.run(
        [
            "gh",
            "api",
            f"repos/{repo}/actions/workflows/{workflow}/runs?{query}&per_page=100",
        ],
        check=True,
        stdout=subprocess.PIPE,
        text=True,
        timeout=60,
    )
    return json.loads(result.stdout)["workflow_runs"]


def findings(commit, now, fetch):
    results = [
        main_finding(workflow, fetch(workflow, f"head_sha={commit}&event=push"), commit)
        for workflow in MAIN_WORKFLOWS
    ]
    results += [
        weekly_finding(workflow, fetch(workflow, "branch=main"), now)
        for workflow in WEEKLY_WORKFLOWS
    ]
    return [result for result in results if result is not None]


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Refuse a release commit without a green full suite on main "
        "and green weekly checks."
    )
    parser.add_argument("--repo", required=True, help="OWNER/REPO")
    parser.add_argument("--commit", required=True, help="full commit of the release")
    args = parser.parse_args(argv)
    found = findings(
        args.commit,
        datetime.now(timezone.utc),
        lambda workflow, query: github_runs(args.repo, workflow, query),
    )
    for finding in found:
        print(finding)
    if found:
        print(
            "Fix the cause, or run the missing workflow on main. "
            "Then run the failed job of the release gate again."
        )
        return 1
    print(
        f"{len(MAIN_WORKFLOWS)} workflows are green on main for {args.commit}, "
        f"and {len(WEEKLY_WORKFLOWS)} weekly workflows are green."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
