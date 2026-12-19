package mock
import "context"
type Provider struct{}
type Completion struct { Text string `json:"text"`; Model string `json:"model"` }
func (Provider) Complete(_ context.Context, prompt string) (Completion, error) { return Completion{Text: prompt, Model: "mock"}, nil }
