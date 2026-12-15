param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
$app = Get-Item -LiteralPath $Exe
$version = $app.VersionInfo.FileVersion
$stage = Join-Path $PSScriptRoot ('msi-build-' + [guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $stage)
$cab = Join-Path $stage 'app.cab'
$ddf = Join-Path $stage 'app.ddf'
@"
.OPTION EXPLICIT
.Set Cabinet=ON
.Set Compress=ON
.Set CompressionType=MSZIP
.Set CabinetNameTemplate=app.cab
.Set DiskDirectoryTemplate=.
"$($app.FullName)" WakeTimerExe
"@ | Set-Content -LiteralPath $ddf -Encoding ascii
Push-Location $stage
try {
    & makecab.exe /F $ddf | Out-Null
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath $cab)) { throw 'Cabinet build failed' }
} finally { Pop-Location }

function Invoke-Com($Object, $Name, [object[]]$Arguments = @(), $Operation = 'InvokeMethod') {
    for ($i = 0; $i -lt $Arguments.Count; $i++) {
        if ($null -ne $Arguments[$i]) { $Arguments[$i] = $Arguments[$i].PSObject.BaseObject }
    }
    try { $Object.GetType().InvokeMember($Name, $Operation, $null, $Object, $Arguments) }
    catch { throw "$Name failed: $($_.Exception.Message)" }
}
function Sql([string]$Query, $Record = $null) {
    $view = Invoke-Com $database OpenView @($Query)
    try {
        if ($null -eq $Record) { [void](Invoke-Com $view Execute) }
        else { [void](Invoke-Com $view Execute @($Record)) }
    } finally {
        [void](Invoke-Com $view Close)
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
    }
}
function Table([string]$Name, [string]$Columns, [string]$Keys) {
    Sql ('CREATE TABLE `{0}` ({1} PRIMARY KEY {2})' -f $Name, $Columns, $Keys)
}
function Row([string]$Table, [string]$Columns, [object[]]$Values) {
    $record = Invoke-Com $installer CreateRecord @($Values.Count)
    try {
        for ($i=0; $i -lt $Values.Count; $i++) {
            $v = $Values[$i]
            if ($null -eq $v) { continue }
            if ($v -is [int]) { [void](Invoke-Com $record IntegerData @(($i+1),$v) SetProperty) }
            else { [void](Invoke-Com $record StringData @(($i+1),[string]$v) SetProperty) }
        }
        $parameters = (@('?') * $Values.Count) -join ', '
        Sql ('INSERT INTO `{0}` ({1}) VALUES ({2})' -f $Table, $Columns, $parameters) $record
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record) }
}

$installer = New-Object -ComObject WindowsInstaller.Installer
$msi = Join-Path $stage 'WakeTimer-Setup.msi'
$database = $installer.OpenDatabase([string]$msi, 3)
$product = '{F4A43563-2871-4DEA-A3E0-8E4A990AC337}'
$upgrade = '{E340A769-5408-4EAA-A5E4-E3B149F0385F}'
try {
    Table Property '`Property` CHAR(72) NOT NULL, `Value` CHAR(0) NOT NULL' '`Property`'
    Table Directory '`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE' '`Directory`'
    Table Component '`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72)' '`Component`'
    Table Feature '`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL' '`Feature`'
    Table FeatureComponents '`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL' '`Feature_`, `Component_`'
    Table File '`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL' '`File`'
    Table Media '`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72)' '`DiskId`'
    Table Registry '`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL, `Name` CHAR(255), `Value` CHAR(0), `Component_` CHAR(72) NOT NULL' '`Registry`'
    Table Shortcut '`Shortcut` CHAR(72) NOT NULL, `Directory_` CHAR(72) NOT NULL, `Name` CHAR(128) NOT NULL LOCALIZABLE, `Component_` CHAR(72) NOT NULL, `Target` CHAR(72) NOT NULL, `Arguments` CHAR(255), `Description` CHAR(255) LOCALIZABLE, `Hotkey` SHORT, `Icon_` CHAR(72), `IconIndex` SHORT, `ShowCmd` SHORT, `WkDir` CHAR(72)' '`Shortcut`'
    Table Icon '`Name` CHAR(72) NOT NULL, `Data` OBJECT NOT NULL' '`Name`'
    foreach ($sequence in 'InstallUISequence','InstallExecuteSequence','AdminExecuteSequence') {
        Table $sequence '`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT' '`Action`'
    }
    $properties = [ordered]@{
        ProductCode=$product; UpgradeCode=$upgrade; ProductName='WakeTimer'; ProductVersion=$version
        ProductLanguage='1033'; Manufacturer='WakeTimer'; ARPPRODUCTICON='WakeTimer.ico'
        ARPNOMODIFY='1'; ARPNOREPAIR='1'; INSTALLLEVEL='1'
    }
    foreach ($name in $properties.Keys) { Row Property '`Property`, `Value`' @($name, $properties[$name]) }
    foreach ($folder in @(
        @('TARGETDIR',$null,'SourceDir'),
        @('LocalAppDataFolder','TARGETDIR','.'),
        @('UserPrograms','LocalAppDataFolder','Programs'),
        @('INSTALLFOLDER','UserPrograms','WAKETI~1|WakeTimer'),
        @('ProgramMenuFolder','TARGETDIR','.')
    )) { Row Directory '`Directory`, `Directory_Parent`, `DefaultDir`' $folder }
    Row Component '`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`' @('Executable','{034E594B-8422-449D-A571-013111788B83}','INSTALLFOLDER',256,'WakeTimerExe')
    Row Component '`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`' @('StartMenuEntry','{860BD6FC-295C-41E7-BA9F-3D5C76B16E62}','ProgramMenuFolder',4,'ShortcutInstalled')
    Row Feature '`Feature`, `Title`, `Display`, `Level`, `Attributes`' @('Main','WakeTimer',1,1,0)
    foreach ($component in 'Executable','StartMenuEntry') { Row FeatureComponents '`Feature_`, `Component_`' @('Main',$component) }
    Row File '`File`, `Component_`, `FileName`, `FileSize`, `Version`, `Attributes`, `Sequence`' @('WakeTimerExe','Executable','WAKETI~1.EXE|WakeTimer.exe',[int]$app.Length,$version,512,1)
    Row Registry '`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`' @('ShortcutInstalled',1,'Software\WakeTimer\Installer','StartMenu','#1','StartMenuEntry')
    Row Shortcut '`Shortcut`, `Directory_`, `Name`, `Component_`, `Target`, `Description`, `WkDir`' @('WakeTimerShortcut','ProgramMenuFolder','WakeTimer','StartMenuEntry','[#WakeTimerExe]','Keep your PC awake for a set duration.','INSTALLFOLDER')
    Row Media '`DiskId`, `LastSequence`, `Cabinet`' @(1,1,'#app.cab')
    foreach ($item in @(@('_Streams','`Name`, `Data`','app.cab',$cab), @('Icon','`Name`, `Data`','WakeTimer.ico',(Join-Path $PSScriptRoot 'WakeTimer.ico')))) {
        $record = Invoke-Com $installer CreateRecord @(2)
        try {
            [void](Invoke-Com $record StringData @(1,$item[2]) SetProperty)
            [void](Invoke-Com $record SetStream @(2,$item[3]))
            Sql ('INSERT INTO `{0}` ({1}) VALUES (?, ?)' -f $item[0],$item[1]) $record
        } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record) }
    }
    $execute = [ordered]@{
        CostInitialize=800; FileCost=900; CostFinalize=1000; InstallValidate=1400; InstallInitialize=1500
        ProcessComponents=1600; UnpublishFeatures=1800; RemoveRegistryValues=2600; RemoveShortcuts=3200
        RemoveFiles=3500; RemoveFolders=3600; InstallFiles=4000; CreateShortcuts=4500
        WriteRegistryValues=5000; RegisterProduct=6100; PublishFeatures=6300; PublishProduct=6400; InstallFinalize=6600
    }
    $ui = [ordered]@{ CostInitialize=800; FileCost=900; CostFinalize=1000; ExecuteAction=1300 }
    $admin = [ordered]@{ CostInitialize=800; FileCost=900; CostFinalize=1000; InstallValidate=1400; InstallInitialize=1500; InstallFiles=4000; InstallAdminPackage=4200; InstallFinalize=6600 }
    $sequences = @{InstallUISequence=$ui; InstallExecuteSequence=$execute; AdminExecuteSequence=$admin}
    foreach ($entry in $sequences.GetEnumerator()) {
        foreach ($action in $entry.Value.GetEnumerator()) {
            Row $entry.Key '`Action`, `Sequence`' @($action.Key,[int]$action.Value)
        }
    }
    $summary = Invoke-Com $database SummaryInformation @(20) GetProperty
    try {
        $metadata = @{ 1=1252; 2='WakeTimer Setup'; 3='WakeTimer'; 4='WakeTimer'; 5='Installer'; 7='x64;1033'; 9='{EA59FB90-9D54-4B44-BBA7-44D51EF6C48F}'; 14=200; 15=10; 19=2 }
        foreach ($entry in $metadata.GetEnumerator()) {
            [void](Invoke-Com $summary Property @([int]$entry.Key,$entry.Value) SetProperty)
        }
        [void](Invoke-Com $summary Persist)
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($summary) }
    [void](Invoke-Com $database Commit)
} finally {
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
}
Copy-Item -LiteralPath $msi -Destination $Output -Force
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
