<?php

// Runs every case in ../cases through mtdowling/jmespath.php 2.11.0 and writes
// self-contained fixtures to ../fixtures/<group>.json plus ../fixtures/manifest.json.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use JmesPath\AstRuntime;
use JmesPath\DebugRuntime;
use JmesPath\Lexer;
use JmesPath\SyntaxErrorException;
use JmesPath\Utils;

$casesDir = dirname(__DIR__) . '/cases';
$outDir = dirname(__DIR__) . '/fixtures';
@mkdir($outDir, 0o755, true);

$installed = json_decode(
    (string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'),
    true,
    flags: JSON_THROW_ON_ERROR
);
$versions = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $versions[$package['name']] = $package['version'];
}
ksort($versions);

$jsonFlags = JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR;

$files = glob($casesDir . '/*.json') ?: [];
sort($files);

$manifestFiles = [];
$totalCases = 0;

foreach ($files as $file) {
    $group = basename($file, '.json');
    // Decode as stdClass so empty JSON objects ({}) remain distinct from empty arrays ([]).
    $doc = json_decode((string) file_get_contents($file), false, flags: JSON_THROW_ON_ERROR);
    $outCases = [];

    foreach ($doc->cases as $case) {
        $entry = [
            'id' => $case->id,
            'fn' => $case->fn,
        ];
        foreach (['expression', 'data', 'value', 'a', 'b', 'start', 'stop', 'step'] as $field) {
            if (property_exists($case, $field)) {
                $entry[$field] = $case->{$field};
            }
        }
        $entry['out'] = dispatchCase($case);
        $outCases[] = $entry;
    }

    $fixture = [
        'generated_by' => [
            'format_version' => 1,
            'generator' => 'conformance/php/generate.php',
            'php' => PHP_VERSION,
            'packages' => $versions,
        ],
        'group' => $group,
        'cases' => $outCases,
    ];

    $filename = $group . '.json';
    file_put_contents($outDir . '/' . $filename, json_encode($fixture, $jsonFlags) . "\n");
    $manifestFiles[$filename] = count($outCases);
    $totalCases += count($outCases);
}

$manifest = [
    'format_version' => 1,
    'generator' => 'conformance/php/generate.php',
    'php' => PHP_VERSION,
    'packages' => $versions,
    'files' => $manifestFiles,
    'total_cases' => $totalCases,
];

file_put_contents($outDir . '/manifest.json', json_encode($manifest, $jsonFlags) . "\n");

function dispatchCase(object $case): array
{
    $fn = $case->fn;

    if ($fn === 'search') {
        $runtime = new AstRuntime();
        try {
            $result = $runtime($case->expression, $case->data);
            return [
                'ok' => true,
                'result' => $result,
            ];
        } catch (SyntaxErrorException $e) {
            return [
                'ok' => false,
                'error_kind' => 'syntax',
                'error_message' => $e->getMessage(),
            ];
        } catch (\RuntimeException | \InvalidArgumentException $e) {
            return [
                'ok' => false,
                'error_kind' => 'runtime',
                'error_message' => $e->getMessage(),
            ];
        }
    }

    if ($fn === 'tokenize') {
        $lexer = new Lexer();
        return [
            'ok' => true,
            'tokens' => $lexer->tokenize($case->expression),
        ];
    }

    if ($fn === 'type') {
        return [
            'ok' => true,
            'type' => Utils::type($case->value),
        ];
    }

    if ($fn === 'is_truthy') {
        return [
            'ok' => true,
            'result' => Utils::isTruthy($case->value),
        ];
    }

    if ($fn === 'is_array') {
        return [
            'ok' => true,
            'result' => Utils::isArray($case->value),
        ];
    }

    if ($fn === 'is_object') {
        return [
            'ok' => true,
            'result' => Utils::isObject($case->value),
        ];
    }

    if ($fn === 'is_equal') {
        return [
            'ok' => true,
            'result' => Utils::isEqual($case->a, $case->b),
        ];
    }

    if ($fn === 'slice') {
        $start = property_exists($case, 'start') ? $case->start : null;
        $stop = property_exists($case, 'stop') ? $case->stop : null;
        $step = property_exists($case, 'step') ? $case->step : 1;
        try {
            return [
                'ok' => true,
                'result' => Utils::slice($case->value, $start, $stop, $step),
            ];
        } catch (\RuntimeException | \InvalidArgumentException $e) {
            return [
                'ok' => false,
                'error_kind' => 'runtime',
                'error_message' => $e->getMessage(),
            ];
        }
    }

    if ($fn === 'debug') {
        $stream = fopen('php://memory', 'r+');
        if ($stream === false) {
            throw new \RuntimeException('Failed to open memory stream');
        }
        $debug = new DebugRuntime(new AstRuntime(), $stream);
        $result = $debug($case->expression, $case->data);
        rewind($stream);
        $text = (string) stream_get_contents($stream);
        fclose($stream);

        $expectedHeaders = ['Expression', 'Tokens', 'AST', 'Data', 'Result', 'Time'];
        $presentHeaders = [];
        foreach ($expectedHeaders as $header) {
            if (str_contains($text, $header . "\n")) {
                $presentHeaders[] = $header;
            }
        }

        return [
            'ok' => true,
            'result' => $result,
            'sections' => $presentHeaders,
        ];
    }

    throw new \InvalidArgumentException("Unknown conformance fn: {$fn}");
}
