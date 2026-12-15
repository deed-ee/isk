"""Compile and evaluate submitted files only inside disposable Linux namespaces."""

from pathlib import Path
import resource
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
APP = HERE.parents[1] / "showcase/shipping/src"
EXT = {"isk": "isk", "python": "py", "rust": "rs"}
SYSROOT = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
ISK = shutil.which("isk")


def starter(lang):
    base = APP if lang == "isk" else HERE
    return {name: (base / f"{name}.{EXT[lang]}").read_text() for name in ("main", "pricing")}


def limits():
    for key, value in [(resource.RLIMIT_CPU, 10), (resource.RLIMIT_FSIZE, 16 << 20),
                       (resource.RLIMIT_AS, 3 << 30), (resource.RLIMIT_CORE, 0)]:
        resource.setrlimit(key, (value, value))


def isolated(files, command):
    with tempfile.TemporaryDirectory() as work:
        for name, body in files.items():
            (Path(work) / name).write_text(body)
        args = [
            "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib",
            "--symlink", "usr/lib64", "/lib64", "--symlink", "usr/bin", "/bin",
            "--symlink", "/usr/bin/gcc", "/etc/alternatives/cc",
            "--proc", "/proc", "--dev", "/dev", "--size", str(96 << 20), "--tmpfs", "/tmp",
            "--ro-bind", SYSROOT, "/rust", "--ro-bind", ISK, "/isk",
            "--ro-bind", work, "/src", "--chdir", "/tmp", "--clearenv",
            "--setenv", "PATH", "/rust/bin:/usr/bin", "--setenv", "LC_ALL", "C.UTF-8",
            *command,
        ]
        with tempfile.TemporaryFile() as output:
            result = subprocess.run(args, stdin=subprocess.DEVNULL, stdout=output,
                                    stderr=subprocess.STDOUT, timeout=20, preexec_fn=limits,
                                    env={"PATH": "/usr/bin"})
            output.seek(0)
            return result.returncode, output.read(8192).decode(errors="replace")


def vectors(task):
    for grams in (1, 1000, 1001, 5000, 5001, 30000):
        for subtotal in (4999, 5000, 10000):
            for express in (False, True):
                free = not express and subtotal >= 5000 and (task != "weight" or grams <= 5000)
                premium = (750 if task == "premium" and grams > 5000 else 500) if express else 0
                base = 395 if grams <= 1000 else 595 if grams <= 5000 else 995
                cost = 0 if free else base + premium
                expected = [int(free), cost, "Köln-42", "Next day" if express else "3–5 days",
                            cost, subtotal + cost]
                if task == "premium":
                    expected.extend([premium, premium])
                yield grams, subtotal, express, expected


def verify(lang, task, files):
    # Replace the demo entry, not any function under test. Compare observed
    # values outside the sandbox; never send the oracle to the model.
    py = lang == "python"
    marker = 'if __name__ ==' if py else "fn main()"
    main = files["main"].split(marker)[0]
    lines = [] if py else ["fn main() {"]
    expected = []
    for idx, (g, s, e, values) in enumerate(vectors(task)):
        flag = str(e) if py else str(e).lower()
        args = f"{g}, {s}, {flag}"
        free = f"free_shipping({args if task == 'weight' else f'{s}, {flag}'})"
        method = "express" if e else "standard"
        call = f'checkout("Köln-42", {g}, {s}, "{method}")'
        lines.append(f"r{idx} = {call}" if py else f"let r{idx} = {call};")
        fields = ["order_id", "delivery", "shipping_cents", "total_cents"]
        if task == "premium":
            fields.append("premium_cents")
        expressions = [free, f"quote({args})", *(f"r{idx}.{field}" for field in fields)]
        if task == "premium":
            prefix = "pricing." if py else "pricing::"
            expressions.append(f"{prefix}premium({g}, {flag})")
        for j, expr in enumerate(expressions):
            if j == 0:
                expr = f"int({expr})" if py else f"if {expr} {{ 1 }} else {{ 0 }}"
            if py:
                lines.append(f"print({expr})")
            elif lang == "rust":
                lines.append(f'println!("{{}}", {expr});')
            else:
                lines.append(f"let out{idx}_{j} = print({expr});")
        expected.extend(map(str, values))
    for name in ("verify_free", "verify_checkout", "verify_express", "verify_standard"):
        if py:
            lines.append(f"print(int({name}()))")
        elif lang == "rust":
            lines.append(f'println!("{{}}", {name}() as u8);')
        else:
            lines.append(f"let check_{name} = print(if {name}() {{ 1 }} else {{ 0 }});")
        expected.append("1")
    if not py:
        lines.append("}")
    inputs = {f"main.{EXT[lang]}": main + "\n" + "\n".join(lines),
              f"pricing.{EXT[lang]}": files["pricing"]}
    commands = {
        "isk": ["/isk", "run", "/src/main.isk"],
        "rust": ["sh", "-ec", "rustc -Awarnings /src/main.rs -o /tmp/app; /tmp/app"],
        "python": ["python3", "-B", "/src/main.py"],
    }
    try:
        status, text = isolated(inputs, commands[lang])
    except subprocess.TimeoutExpired:
        return "timeout"
    if status:
        # Avoid disclosing generated test cases via compiler source excerpts.
        return "build/run error: " + text.splitlines()[0][:220] if text else "execution failed"
    if text.splitlines() != expected:
        return "output mismatch on hidden shipping cases"
    return "pass"


if __name__ == "__main__":
    for language in EXT:
        result = verify(language, "baseline", starter(language))
        print(language, result)
        assert result == "pass"
