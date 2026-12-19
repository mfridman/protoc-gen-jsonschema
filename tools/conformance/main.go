// Command conformance supplies independent ProtoJSON and Protovalidate results.
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"

	"buf.build/go/protovalidate"
	"google.golang.org/protobuf/encoding/protojson"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protodesc"
	"google.golang.org/protobuf/reflect/protoreflect"
	"google.golang.org/protobuf/types/descriptorpb"
	"google.golang.org/protobuf/types/dynamicpb"
)

type input struct {
	Message string          `json:"message"`
	Value   json.RawMessage `json:"value"`
}

type result struct {
	Value json.RawMessage `json:"value"`
	Valid bool            `json:"valid"`
	Error string          `json:"error,omitempty"`
}

func run() error {
	if len(os.Args) != 2 {
		return fmt.Errorf("usage: conformance DESCRIPTOR_SET")
	}
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		return err
	}
	var set descriptorpb.FileDescriptorSet
	if err := proto.Unmarshal(data, &set); err != nil {
		return err
	}
	files, err := protodesc.NewFiles(&set)
	if err != nil {
		return err
	}
	types := dynamicpb.NewTypes(files)
	validator, err := protovalidate.New()
	if err != nil {
		return err
	}
	var inputs []input
	if err := json.NewDecoder(os.Stdin).Decode(&inputs); err != nil {
		return err
	}
	results := make([]result, 0, len(inputs))
	for _, item := range inputs {
		desc, err := files.FindDescriptorByName(protoreflect.FullName(item.Message))
		if err != nil {
			return err
		}
		message := dynamicpb.NewMessage(desc.(protoreflect.MessageDescriptor))
		if err := (protojson.UnmarshalOptions{Resolver: types}).Unmarshal(item.Value, message); err != nil {
			return err
		}
		validation := validator.Validate(message)
		encoded, err := (protojson.MarshalOptions{Resolver: types}).Marshal(message)
		if err != nil {
			return err
		}
		entry := result{Value: encoded, Valid: validation == nil}
		if validation != nil {
			var violation *protovalidate.ValidationError
			if !errors.As(validation, &violation) {
				return fmt.Errorf("validate %s: %w", item.Message, validation)
			}
			entry.Error = validation.Error()
		}
		results = append(results, entry)
	}
	return json.NewEncoder(os.Stdout).Encode(results)
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
