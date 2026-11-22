param(
    [switch]$Smoke,
    [int]$BatchSize = 4,
    [int]$TrainableLayers = 6,
    [int]$MaxLength = 384,
    [int]$Epochs = 3,
    [string]$Engine
)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $python = Join-Path $PSScriptRoot '.venv\Scripts\python.exe'
    if (-not (Test-Path $python)) {
        & py -3.12 -m venv .venv
        if ($LASTEXITCODE -ne 0) { throw 'Could not create the Python 3.12 environment.' }
    }
    & $python -m pip install 'torch==2.12.1' --index-url https://download.pytorch.org/whl/cu130
    if ($LASTEXITCODE -ne 0) { throw 'CUDA PyTorch installation failed.' }
    & $python -m pip install -r requirements.txt
    if ($LASTEXITCODE -ne 0) { throw 'Training dependencies could not be installed.' }
    & $python -c "import torch; assert torch.cuda.is_available(), 'CUDA unavailable'; print(torch.__version__, torch.version.cuda, torch.cuda.get_device_name(0)); x=torch.ones(32,32,device='cuda'); print((x@x)[0,0].item())"
    if ($LASTEXITCODE -ne 0) { throw 'The CUDA tensor check failed.' }
    $stem = if ($Smoke) { 'smoke' } else { 'run' }
    $corpus = Join-Path $PSScriptRoot "artifacts\$stem\corpus"
    $results = Join-Path $PSScriptRoot "artifacts\$stem\results"
    $prepare = @('prepare.py', '--source', 'artifacts\source', '--output', $corpus)
    if ($Smoke) { $prepare += '--fixture' }
    & $python @prepare
    if ($LASTEXITCODE -ne 0) { throw 'Corpus preparation failed.' }
    $training = @('train.py', '--device', 'cuda', '--corpus', $corpus, '--output', $results,
                  '--batch-size', $BatchSize, '--trainable-layers', $TrainableLayers,
                  '--epochs', $Epochs, '--max-length', $MaxLength, '--accumulation',
                  [int][Math]::Ceiling(16.0 / $BatchSize))
    if ($Smoke) { $training += '--smoke' }
    if ($Engine) { $training += @('--engine', $Engine) }
    & $python @training
    if ($LASTEXITCODE -ne 0) { throw 'Model training or evaluation failed.' }
    if (-not $Smoke) { Write-Output "Result archive: $results\driftguard-windows-training.zip" }
} finally {
    Pop-Location
}
