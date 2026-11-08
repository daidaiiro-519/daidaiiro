// Package publishedlanguage は、公開された言葉。AI と人へ公開する入力 ・ 出力 ・ Concrete を書く型のスキーマと、
// error の instruction と next の定型を、バイナリに埋め込んで持つ。
package publishedlanguage

import (
	"embed"
	"encoding/json"
	"errors"
)

//go:embed v1/*.json v1/*.html
var files embed.FS

// 公開された言葉のスキーマの $id。v1/*.json の $id と同じ。
const (
	AbstractID         = "urn:semantic-agent-schema:abstract:v1"
	VocabularyID       = "urn:semantic-agent-schema:vocabulary:v1"
	ArgumentsID        = "urn:semantic-agent-schema:arguments:v1"
	PatchID            = "urn:semantic-agent-schema:patch:v1"
	JudgmentResponseID = "urn:semantic-agent-schema:judgment-response:v1"
	SearchResponseID   = "urn:semantic-agent-schema:search-response:v1"
	DesignSystemID     = "urn:semantic-agent-schema:design-system:v1"
	DesignTokensID     = "urn:semantic-agent-schema:design-tokens:v1"
)

// Schemas は、v1 のスキーマのファイル名。
var Schemas = []string{
	"abstract.schema.json",
	"vocabulary.schema.json",
	"dialect.schema.json",
	"arguments.schema.json",
	"event.schema.json",
	"prompt.schema.json",
	"patch.schema.json",
	"judgment-response.schema.json",
	"search-response.schema.json",
	"design-system.schema.json",
	"design-tokens.schema.json",
}

// Read は、v1 のファイルのバイト列を返す。無い名前なら error を返す。
func Read(name string) ([]byte, error) {
	return files.ReadFile("v1/" + name)
}

// Schema は、$id の公開された言葉のスキーマを、読んだ値で返す。無ければ error を返す。
func Schema(id string) (map[string]any, error) {
	for _, name := range Schemas {
		content, err := Read(name)
		if err != nil {
			return nil, err
		}
		var schema map[string]any
		if err := json.Unmarshal(content, &schema); err != nil {
			return nil, err
		}
		if schema["$id"] == id {
			return schema, nil
		}
	}
	return nil, errors.New("no published schema " + id)
}

// CatalogTemplate は、デザインシステムのカタログ（x-view が design-system のインスタンス）を描くテンプレートのファイル名。
// カタログは Semantic Agent Schema が持つので、使う側の templates には書かない。
const CatalogTemplate = "catalog.html"
