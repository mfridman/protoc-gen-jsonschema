// Command upstream exports Protovalidate cases and their expected outcomes.
package main

import (
	"encoding/json"
	"fmt"
	"log"
	"maps"
	"os"
	"path/filepath"
	"slices"

	"github.com/bufbuild/protovalidate/tools/internal/gen/buf/validate/conformance/harness"
	"github.com/bufbuild/protovalidate/tools/protovalidate-conformance/internal/cases"
	"google.golang.org/protobuf/encoding/protojson"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/types/descriptorpb"
)

type testCase struct {
	Message string          `json:"message"`
	Value   json.RawMessage `json:"value"`
	Valid   bool            `json:"valid"`
	Skip    string          `json:"skip,omitempty"`
}

func run(dir string) error {
	inputs := make(map[string]testCase)
	files := make(map[string]*descriptorpb.FileDescriptorProto)
	for suiteName, suite := range cases.GlobalSuites() {
		req, err := suite.ToRequestProto(nil)
		if err != nil {
			return fmt.Errorf("%s: %w", suiteName, err)
		}
		for _, file := range req.GetFdset().GetFile() {
			files[file.GetName()] = file
		}
		for name, test := range suite {
			id := suiteName + "/" + name
			entry := testCase{Message: string(test.Message.ProtoReflect().Descriptor().FullName())}
			switch want := test.Expected.ToProto().GetResult().(type) {
			case *harness.TestResult_Success:
				entry.Valid = want.Success
			case *harness.TestResult_ValidationError:
				entry.Valid = false
			case *harness.TestResult_CompilationError:
				entry.Skip = "compilation error"
			case *harness.TestResult_RuntimeError:
				entry.Skip = "runtime error"
			default:
				return fmt.Errorf("%s: unknown expected result %T", id, want)
			}
			if entry.Skip == "" {
				data, err := protojson.Marshal(test.Message)
				if err != nil {
					entry.Skip = "no ProtoJSON: " + err.Error()
				} else {
					entry.Value = data
				}
			}
			inputs[id] = entry
		}
	}
	var set descriptorpb.FileDescriptorSet
	for _, name := range slices.Sorted(maps.Keys(files)) {
		set.File = append(set.File, files[name])
	}
	descriptors, err := (proto.MarshalOptions{Deterministic: true}).Marshal(&set)
	if err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(dir, "descriptors.bin"), descriptors, 0o644); err != nil {
		return err
	}
	data, err := json.Marshal(inputs)
	if err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(dir, "cases.json"), data, 0o644)
}

func main() {
	if len(os.Args) != 2 {
		log.Fatal("usage: upstream OUTPUT_DIR")
	}
	if err := run(os.Args[1]); err != nil {
		log.Fatal(err)
	}
}
