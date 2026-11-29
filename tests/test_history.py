import json
import subprocess

from driftguard.history import GitManifestHistoryMiner, adjacent_version_pairs, parse_tool_manifest


def manifest(description):
    return {
        "tools": [
            {
                "name": "search_repo",
                "description": description,
                "inputSchema": {
                    "type": "object",
                    "properties": {"query": {"type": "string"}},
                    "required": ["query"],
                },
            }
        ]
    }


def initialize_repo(path):
    path.mkdir()
    subprocess.run(["git", "init"], cwd=path, check=True, capture_output=True)
    subprocess.run(["git", "config", "user.email", "test@example.com"], cwd=path, check=True)
    subprocess.run(["git", "config", "user.name", "DriftGuard Test"], cwd=path, check=True)


def commit(repo, message):
    subprocess.run(["git", "add", "-A"], cwd=repo, check=True)
    subprocess.run(["git", "commit", "-m", message], cwd=repo, check=True, capture_output=True)


def test_recursive_manifest_parser_finds_tool_definitions():
    tools = parse_tool_manifest(json.dumps(manifest("Search files.")))
    assert len(tools) == 1
    assert tools[0]["name"] == "search_repo"


def test_git_history_miner_extracts_changed_versions(tmp_path):
    repo = tmp_path / "repo"
    initialize_repo(repo)

    path = repo / "tools.json"
    path.write_text(json.dumps(manifest("Search files.")), encoding="utf-8")
    commit(repo, "v1")

    path.write_text(json.dumps(manifest("Search files more clearly.")), encoding="utf-8")
    commit(repo, "v2")

    miner = GitManifestHistoryMiner(
        repo,
        repository_id="owner/repo",
        manifest_paths=["tools.json"],
    )
    versions = miner.mine()
    pairs = adjacent_version_pairs(versions)

    assert len(versions) == 2
    assert len(pairs) == 1
    assert pairs[0][0].tool["description"] == "Search files."
    assert pairs[0][1].tool["description"] == "Search files more clearly."
    assert all(version.committed_at is not None for version in versions)
    assert all("T" in version.committed_at for version in versions if version.committed_at)


def test_git_history_miner_follows_file_renames_without_breaking_lineage(tmp_path):
    repo = tmp_path / "repo"
    initialize_repo(repo)

    old_path = repo / "tools.json"
    old_path.write_text(json.dumps(manifest("Search files.")), encoding="utf-8")
    commit(repo, "initial tool manifest")

    new_dir = repo / "config"
    new_dir.mkdir()
    subprocess.run(
        ["git", "mv", "tools.json", "config/tools.json"],
        cwd=repo,
        check=True,
    )
    commit(repo, "move tool manifest")

    new_path = repo / "config" / "tools.json"
    new_path.write_text(json.dumps(manifest("Search files and symbols.")), encoding="utf-8")
    commit(repo, "expand search description")

    versions = GitManifestHistoryMiner(
        repo,
        repository_id="owner/repo",
        manifest_paths=["config/tools.json"],
    ).mine()
    pairs = adjacent_version_pairs(versions)

    assert len(versions) == 2
    assert len(pairs) == 1
    assert versions[0].path == "config/tools.json"
    assert versions[1].path == "config/tools.json"
    assert versions[0].historical_path == "tools.json"
    assert versions[1].historical_path == "config/tools.json"
    assert pairs[0][0].tool["description"] == "Search files."
    assert pairs[0][1].tool["description"] == "Search files and symbols."


def test_git_history_miner_reads_commit_timestamps_with_history(tmp_path, monkeypatch):
    repo = tmp_path / "repo"
    initialize_repo(repo)
    committed_at = "2026-01-02T03:04:05+05:30"
    monkeypatch.setenv("GIT_COMMITTER_DATE", committed_at)
    for name in ("one.json", "two.json"):
        (repo / name).write_text(json.dumps(manifest("Search files.")), encoding="utf-8")
    commit(repo, "add two tool manifests")
    miner = GitManifestHistoryMiner(
        repo, repository_id="owner/repo", manifest_paths=["one.json", "two.json"]
    )
    git = miner._git
    calls = []

    def record_git(*args, **kwargs):
        calls.append(args)
        return git(*args, **kwargs)

    monkeypatch.setattr(miner, "_git", record_git)
    assert [version.committed_at for version in miner.mine()] == [committed_at, committed_at]
    assert [args[0] for args in calls] == ["log", "show", "log", "show"]


def test_git_history_miner_follows_renames_with_unicode_paths(tmp_path):
    repo = tmp_path / "repo"
    initialize_repo(repo)
    subprocess.run(["git", "config", "core.quotePath", "true"], cwd=repo, check=True)

    old_name = "café tools.json"
    new_name = "renamed tools.json"
    (repo / old_name).write_text(json.dumps(manifest("Search files.")), encoding="utf-8")
    commit(repo, "initial tool manifest")
    subprocess.run(["git", "mv", old_name, new_name], cwd=repo, check=True)
    commit(repo, "rename tool manifest")
    (repo / new_name).write_text(json.dumps(manifest("Search all files.")), encoding="utf-8")
    commit(repo, "update tool manifest")

    versions = GitManifestHistoryMiner(
        repo, repository_id="owner/repo", manifest_paths=[new_name]
    ).mine()

    assert [version.historical_path for version in versions] == [old_name, new_name]
    assert [version.tool["description"] for version in versions] == [
        "Search files.", "Search all files."
    ]


def test_git_history_miner_skips_undecodable_or_overly_nested_versions(tmp_path):
    repo = tmp_path / "repo"
    initialize_repo(repo)
    path = repo / "tools.json"
    path.write_bytes(b'{"tools": "\xff\xfe not utf-8"}')
    commit(repo, "binary")
    path.write_text("[" * 100000 + "]" * 100000, encoding="utf-8")
    commit(repo, "deep")
    path.write_text(json.dumps(manifest("Search files.")), encoding="utf-8")
    commit(repo, "valid")

    versions = GitManifestHistoryMiner(
        repo, repository_id="owner/repo", manifest_paths=["tools.json"]
    ).mine()

    assert [version.tool["description"] for version in versions] == ["Search files."]
