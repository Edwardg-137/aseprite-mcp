# Empaqueta el binario para la plataforma de la herramienta Rust activa.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot

Push-Location -LiteralPath $root
try {
    $hostLine = rustc -vV | Select-String '^host: (\S+)$'
    $triple = $hostLine.Matches[0].Groups[1].Value
    $metadata = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -EQ 'aseprite-mcp').version
    $targetDir = Join-Path $root 'target'
    cargo build --release --locked -p aseprite-mcp --target $triple --target-dir $targetDir | Out-Host

    $binary = 'aseprite-mcp'
    if ($triple -like '*-windows-*') {
        $binary += '.exe'
    }
    $executable = Join-Path $targetDir "$triple/release/$binary"
    $docs = @(
        'LICENSE', 'README.md', 'CONTRIBUTING.md', 'docs/instalacion.md',
        'docs/arquitectura.md', 'docs/archivos-gemelos.md', 'docs/comandos.md',
        'assets/aseprite-mcp/banner.png', 'assets/ejemplo/rata-poseida.gif',
        'assets/ejemplo/boceto.png', 'assets/ejemplo/acabado.png', 'assets/ejemplo/validar.png',
        'assets/ejemplo/espinas.png', 'assets/ejemplo/poses.png', 'assets/ejemplo/transicion.png',
        'assets/ejemplo/validar-animacion.png'
    )
    $archive = Join-Path $targetDir "aseprite-mcp-v$version-$triple.zip"
    $temporary = "$archive.$([guid]::NewGuid()).tmp"
    try {
        $zip = [System.IO.Compression.ZipFile]::Open($temporary, 'Create')
        try {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $executable, $binary)
            foreach ($file in $docs) {
                [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $root $file), $file)
            }
        } finally {
            $zip.Dispose()
        }
        [System.IO.File]::Move($temporary, $archive, $true)
    } finally {
        [System.IO.File]::Delete($temporary)
    }
    $archive
} finally {
    Pop-Location
}
