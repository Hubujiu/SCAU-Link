param([string]$Executable)
$ErrorActionPreference="Stop"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Path (Join-Path $PSScriptRoot 'NshUi.cs') -ReferencedAssemblies UIAutomationClient, UIAutomationTypes, WindowsBase
[NshUi]::SmokeNsh($Executable)
