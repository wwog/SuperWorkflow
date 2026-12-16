"""Phase 0 only. Rehearse merge intent recovery in disposable local repositories."""
import os
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", "-C", "repo", *args], text=True).strip()


def persist(stop):
    with sqlite3.connect("runtime.db") as db:
        db.execute("CREATE TABLE intent (target, old, new)")
        db.execute("INSERT INTO intent VALUES (?, ?, ?)",
                   (git("symbolic-ref", "HEAD"), git("rev-parse", "HEAD"), git("rev-parse", "candidate")))
    if stop == "intent":
        os._exit(75)
    git("read-tree", "-m", "-u", "HEAD", "candidate")
    if stop == "index":
        os._exit(75)
    git("update-ref", "refs/heads/main", "candidate", "HEAD")
    os._exit(75)


def recover():
    with sqlite3.connect("runtime.db") as db:
        ref, old, new = db.execute("SELECT * FROM intent").fetchone()
    if git("symbolic-ref", "HEAD") != ref:
        return "manual"
    tip = git("rev-parse", ref)
    if tip == new:
        return "complete"
    if tip != old or git("diff-files", "--name-only") or git("ls-files", "--others"):
        return "manual"
    index = git("write-tree")
    if index == git("rev-parse", old + "^{tree}"):
        git("read-tree", "-m", "-u", old, new)
    elif index != git("rev-parse", new + "^{tree}"):
        return "manual"
    if git("diff", "--name-only", new) or git("symbolic-ref", "HEAD") != ref:
        return "manual"
    git("update-ref", ref, new, old)
    return "complete"


def exercise(stage, change):
    Path("repo").mkdir()
    git("init", "-q", "-b", "main")
    git("config", "user.name", "Runtime validation")
    git("config", "user.email", "runtime@example.invalid")
    file = Path("repo/file")
    file.write_text("base")
    git("add", "file")
    git("commit", "-qm", "base")
    old = git("rev-parse", "HEAD")
    git("switch", "-qc", "feature")
    file.write_text("merged")
    git("commit", "-qam", "feature")
    git("switch", "-q", "main")
    tree = git("merge-tree", "--write-tree", old, "feature")
    new = git("commit-tree", tree, "-p", old, "-p", "feature", "-m", "merge")
    git("branch", "candidate", new)
    child = subprocess.run([sys.executable, "-c",
                            "import runpy,sys; runpy.run_path(sys.argv[1])['persist'](sys.argv[2])",
                            script, stage])
    assert child.returncode == 75
    if change == "tip":
        git("update-ref", "refs/heads/main", "feature", old)
    elif change:
        file.write_text("user edit")
        if change == "staged":
            git("add", "file")
    before = (git("rev-parse", "HEAD"), git("write-tree"), file.read_text())
    if change and stage != "ref":
        assert recover() == "manual"
        assert before == (git("rev-parse", "HEAD"), git("write-tree"), file.read_text())
    else:
        assert recover() == recover() == "complete"
        assert git("rev-parse", "HEAD") == new
        assert file.read_text() == ("user edit" if change else "merged")
        if not change:
            assert not git("status", "--porcelain")
    print("PASS", stage, change or "clean")


def semantic_regression():
    # Both candidates satisfy their own contract. The combined tree violates A's.
    Path("repo").mkdir()
    git("init", "-q", "-b", "main")
    git("config", "user.name", "Runtime validation")
    git("config", "user.email", "runtime@example.invalid")
    Path("repo/default").write_text("off")
    Path("repo/override").write_text("inherit")
    git("add", ".")
    git("commit", "-qm", "base")
    git("branch", "b")
    Path("repo/default").write_text("on")
    git("commit", "-qam", "A: enable feature")
    git("switch", "-q", "b")
    Path("repo/override").write_text("off")
    git("commit", "-qam", "B: pin override")
    git("switch", "-q", "main")
    before = git("rev-parse", "HEAD")
    tree = git("merge-tree", "--write-tree", "main", "b")

    def enabled(ref):
        override = git("show", ref + ":override")
        return (git("show", ref + ":default") if override == "inherit" else override) == "on"

    assert enabled("main")
    assert git("show", "b:override") == "off"
    assert not enabled(tree)
    assert before == git("rev-parse", "HEAD") and not git("status", "--porcelain")
    print("PASS disjoint files merge cleanly but violate A's acceptance test")


if __name__ == "__main__":
    script = str(Path(__file__).resolve())
    origin = os.getcwd()
    for point in ["intent", "index", "ref"]:
        for mutation in ["", "edit", "staged", "tip"]:
            if point == "ref" and mutation == "tip":
                continue
            with tempfile.TemporaryDirectory() as root:
                os.chdir(root)
                try:
                    exercise(point, mutation)
                finally:
                    os.chdir(origin)

    with tempfile.TemporaryDirectory() as root:
        os.chdir(root)
        try:
            semantic_regression()
        finally:
            os.chdir(origin)
