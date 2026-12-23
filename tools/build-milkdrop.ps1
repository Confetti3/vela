# Builds projectM-4.dll, the MilkDrop engine Vela loads when it is beside
# vela.exe. Needs the Visual Studio C++ build tools. Everything is downloaded
# into target\milk; the result goes to vendor\projectM-4.dll.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = Join-Path $root 'target\milk'
$version = '4.1.8'
New-Item -ItemType Directory -Force $work, (Join-Path $root 'vendor') | Out-Null
Set-Location $work
$sources = @{
    'pm.tar.gz' = @("https://github.com/projectM-visualizer/projectm/releases/download/v$version/libprojectM-$version.tar.gz", "libprojectM-$version")
    'glew.zip'  = @('https://github.com/nigels-com/glew/releases/download/glew-2.2.0/glew-2.2.0-win32.zip', 'glew-2.2.0')
}
foreach ($name in $sources.Keys) {
    if (-not (Test-Path $name)) { Invoke-WebRequest $sources[$name][0] -OutFile $name }
    if (-not (Test-Path $sources[$name][1])) { & "$env:SystemRoot\System32\tar.exe" -xf $name }
}
# projectM draws its picture into the window. Vela wants it in the framebuffer
# that is bound when a frame begins, so these two lines change.
$file = "libprojectM-$version\src\libprojectM\ProjectM.cpp"
$code = [IO.File]::ReadAllText("$work\$file")
if (-not $code.Contains('velaTarget')) {
    $start = "void ProjectM::RenderFrame()`n{`n"
    $final = "glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);`n    glViewport"
    if (-not ($code.Contains($start) -and $code.Contains($final))) { throw 'projectM has changed: check the patch' }
    $code = $code.Replace($start, $start + "    GLint velaTarget = 0;`n    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &velaTarget);`n`n")
    $code = $code.Replace($final, "glBindFramebuffer(GL_DRAW_FRAMEBUFFER, static_cast<GLuint>(velaTarget));`n    glViewport")
    [IO.File]::WriteAllText("$work\$file", $code)
}
# On Windows projectM leaves it to the program to look up OpenGL's functions,
# but with GLEW inside the library only the library itself can do that.
$file = "libprojectM-$version\src\libprojectM\ProjectMCWrapper.cpp"
$code = [IO.File]::ReadAllText("$work\$file")
if (-not $code.Contains('glewInit')) {
    $start = "projectm_handle projectm_create()`n{`n"
    if (-not $code.Contains($start)) { throw 'projectM has changed: check the patch' }
    $ready = "    static bool ready = false;`n    if (!ready)`n    {`n        glewExperimental = GL_TRUE;`n" +
        "        ready = glewInit() == GLEW_OK;`n        while (glGetError() != GL_NO_ERROR) {}`n" +
        "        if (!ready) return nullptr;`n    }`n"
    $code = "#include <GL/glew.h>`n" + $code.Replace($start, $start + $ready)
    [IO.File]::WriteAllText("$work\$file", $code)
}
$studio = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * -latest `
    -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$glew = Join-Path $work 'glew-2.2.0'
$tools = Join-Path $studio 'Common7\IDE\CommonExtensions\Microsoft\CMake'
$commands = @(
    "call `"$studio\VC\Auxiliary\Build\vcvars64.bat`"",
    "set PATH=$tools\CMake\bin;$tools\Ninja;%PATH%",
    ("cmake -S libprojectM-$version -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DENABLE_PLAYLIST=OFF " +
     "-DENABLE_SYSTEM_PROJECTM_EVAL=OFF -DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded " +
     "-DGLEW_INCLUDE_DIR=`"$glew\include`" -DGLEW_USE_STATIC_LIBS=ON -DGLEW_LIBRARY_RELEASE=`"$glew\lib\Release\x64\glew32s.lib`" " +
     "-DGLEW_STATIC_LIBRARY_RELEASE=`"$glew\lib\Release\x64\glew32s.lib`" -DCMAKE_CXX_FLAGS=`"/DGLEW_STATIC /EHsc`" -DCMAKE_C_FLAGS=/DGLEW_STATIC"),
    'cmake --build build --parallel 6'
) -join "`r`nif errorlevel 1 exit /b 1`r`n"
Set-Content build.bat "@echo off`r`n$commands`r`nif errorlevel 1 exit /b 1`r`n"
cmd /c .\build.bat
if ($LASTEXITCODE) { throw 'The build failed' }
$dll = Get-ChildItem build -Recurse -Filter 'projectM-4.dll' | Select-Object -First 1
Copy-Item $dll.FullName (Join-Path $root 'vendor\projectM-4.dll') -Force
Copy-Item "libprojectM-$version\LICENSE.txt" (Join-Path $root 'vendor\projectM-LICENSE.txt') -Force
Get-Item (Join-Path $root 'vendor\projectM-4.dll')
