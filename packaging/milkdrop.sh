#!/bin/sh
# Builds libprojectM, the MilkDrop engine Vela loads when it is beside the
# program, on Linux and on a Mac. tools/build-milkdrop.ps1 does it on Windows.
# usage: milkdrop.sh WORK_FOLDER RESULT_FILE
set -eu
version=4.1.8
work=$1 result=$2 source=$1/libprojectM-$version
mkdir -p "$work"
if [ ! -d "$source" ]; then
    curl -fsSL "https://github.com/projectM-visualizer/projectm/releases/download/v$version/libprojectM-$version.tar.gz" | tar xz -C "$work"
fi
# projectM draws its picture into the window. Vela wants it in the framebuffer
# that is bound when a frame begins, so these two places change.
python3 - "$source/src/libprojectM/ProjectM.cpp" <<'END'
import pathlib, sys
file = pathlib.Path(sys.argv[1])
code = file.read_text()
if "velaTarget" not in code:
    start = "void ProjectM::RenderFrame()\n{\n"
    final = "glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);\n    glViewport"
    assert start in code and final in code, "projectM has changed: check the patch"
    code = code.replace(start, start + "    GLint velaTarget = 0;\n    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &velaTarget);\n\n")
    code = code.replace(final, "glBindFramebuffer(GL_DRAW_FRAMEBUFFER, static_cast<GLuint>(velaTarget));\n    glViewport")
    file.write_text(code)
END
cmake -S "$source" -B "$work/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DENABLE_PLAYLIST=OFF \
    -DENABLE_SYSTEM_PROJECTM_EVAL=OFF -DCMAKE_OSX_ARCHITECTURES="${ARCHS:-}"
cmake --build "$work/build" --parallel
case $(uname) in Darwin) kind=dylib ;; *) kind=so ;; esac
built=$(find "$work/build" -type f -name "libprojectM-4*.$kind*" | head -1)
cp "$built" "$result"
strip -x "$result"
